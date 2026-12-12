use std::collections::{BTreeMap, HashMap, HashSet};

use docx_reader::ReadWarning;
use ir::{
    Block, BlockId, Cell, IrDocument, ListDef, ListId, Row, Table, block_plain_text,
    compute_atomic_row_groups,
};
use normalizer::{NormalizationProfile, QualityWarning, normalize};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Một file nguồn `.docx` đã được snapshot và phân tích sang IR.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceDoc {
    pub id: String,
    pub file_name: String,
    pub original_path: String,
    pub sha256: String,
    pub snapshot_path: String,
    pub estimated_pages: u32,
    pub ir: IrDocument,
    pub warnings: Vec<ReadWarning>,
}

/// Bản ghi một lần chỉnh sửa gắn trên mảnh (SRS Mục 4.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditRecord {
    pub edit_id: String,
    pub kind: String, // "ai_fix" | "local_fix" | "revert"
    pub issue_types: Vec<String>,
    pub region_block_ids: Vec<BlockId>,
    pub before_hash: String,
    pub after_hash: String,
    pub created_at: String,
    pub summary_vi: String,
}

/// Một mảnh nội dung liên mạch được chọn từ một file nguồn (SRS Mục 4.6).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Fragment {
    pub id: String,
    pub source_id: String,
    pub source_name: String,
    /// Danh sách mã khối hoặc cụm hàng bảng (ví dụ `"S1-B0001"` hoặc `"S1-T0001:G2"`).
    pub block_ids: Vec<String>,
    /// Kèm hàng tiêu đề bảng khi chọn cụm hàng giữa bảng (FR-2-12, mặc định true).
    #[serde(default = "default_true")]
    pub include_table_header: bool,
    /// Nối liền với bảng của mảnh đứng ngay trước nếu cùng số cột (FR-3-07).
    #[serde(default)]
    pub join_with_previous_table: bool,
    /// Xem trước 2–3 dòng cho thẻ Bước 3.
    pub preview_text: String,
    /// Nhãn loại nội dung ("Đoạn văn", "Bảng 3 cột – 4 hàng", "Hình ảnh"...).
    pub content_kind: String,
    /// Nếu mảnh đã được sửa ở Bước 4 (AI hoặc sửa nhanh offline), lưu chính xác các khối đã sửa.
    #[serde(default)]
    pub edited_blocks: Option<Vec<Block>>,
    #[serde(default)]
    pub edited_lists: BTreeMap<ListId, ListDef>,
    #[serde(default)]
    pub edits: Vec<EditRecord>,
}

fn default_true() -> bool {
    true
}

/// Thông tin phạm vi các khối thuộc từng mảnh trong tài liệu đã ghép.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FragmentRange {
    pub fragment_id: String,
    pub source_id: String,
    pub source_name: String,
    pub block_ids: Vec<BlockId>,
}

/// Kết quả ghép và chuẩn hóa tài liệu.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComposedDocument {
    pub doc: IrDocument,
    pub fragment_ranges: Vec<FragmentRange>,
    pub warnings: Vec<QualityWarning>,
}

#[derive(Debug, Error)]
pub enum ComposeError {
    #[error("Không tìm thấy file nguồn '{0}'")]
    SourceNotFound(String),

    #[error("Chưa có mảnh nội dung nào để ghép")]
    NoFragments,

    #[error("Tài liệu sau khi ghép vi phạm bất biến IR: {0}")]
    InvariantViolation(String),
}

/// Liệt kê thứ tự tất cả các đơn vị chọn hợp lệ trong một `SourceDoc`
/// (khối thường -> `block.id()`, bảng -> các cụm hàng nguyên tử `table.id:G0`, `table.id:G1`...).
pub fn list_selectable_unit_ids(doc: &IrDocument) -> Vec<String> {
    let mut units = Vec::new();
    for block in &doc.blocks {
        match block {
            Block::Table(t) => {
                let groups = compute_atomic_row_groups(t);
                for g_idx in 0..groups.len() {
                    units.push(format!("{}:G{g_idx}", t.id));
                }
            }
            _ => units.push(block.id().to_string()),
        }
    }
    units
}

/// Gom các `selected_ids` của một file nguồn thành danh sách `Fragment` liền mạch (FR-2-13).
/// Bảo toàn các chỉnh sửa (`edits`/`edited_blocks`) nếu tập `block_ids` của mảnh cũ không đổi.
pub fn build_fragments_for_source(
    source: &SourceDoc,
    selected_ids: &[String],
    existing_fragments: &[Fragment],
    next_frag_seq: &mut usize,
) -> Vec<Fragment> {
    let selected_set: HashSet<&str> = selected_ids.iter().map(String::as_str).collect();
    if selected_set.is_empty() {
        return Vec::new();
    }

    let all_units = list_selectable_unit_ids(&source.ir);
    let mut contiguous_groups: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();

    for unit_id in all_units {
        if selected_set.contains(unit_id.as_str()) {
            current.push(unit_id);
        } else if !current.is_empty() {
            contiguous_groups.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        contiguous_groups.push(current);
    }

    let mut out = Vec::with_capacity(contiguous_groups.len());
    for block_ids in contiguous_groups {
        // Nếu mảnh cũ cùng source và cùng block_ids → giữ nguyên ID và edits (FR-4-U-07)
        if let Some(existing) = existing_fragments
            .iter()
            .find(|f| f.source_id == source.id && f.block_ids == block_ids)
        {
            out.push(existing.clone());
            continue;
        }

        *next_frag_seq += 1;
        let id = format!("F{}", *next_frag_seq);
        let (preview_text, content_kind) = summarize_fragment(source, &block_ids, true);

        out.push(Fragment {
            id,
            source_id: source.id.clone(),
            source_name: source.file_name.clone(),
            block_ids,
            include_table_header: true,
            join_with_previous_table: false,
            preview_text,
            content_kind,
            edited_blocks: None,
            edited_lists: BTreeMap::new(),
            edits: Vec::new(),
        });
    }

    out
}

/// Kiểm tra 2 mảnh liên tiếp có thể nối thành 1 bảng liền không (FR-3-07).
pub fn can_join_adjacent_tables(prev: &Fragment, curr: &Fragment, sources: &[SourceDoc]) -> bool {
    let Ok(prev_blocks) = extract_raw_fragment_blocks(prev, sources) else {
        return false;
    };
    let Ok(curr_blocks) = extract_raw_fragment_blocks(curr, sources) else {
        return false;
    };
    let (Some(Block::Table(t1)), Some(Block::Table(t2))) =
        (prev_blocks.last(), curr_blocks.first())
    else {
        return false;
    };
    if t1.grid_cols.len() != t2.grid_cols.len() {
        return false;
    }
    // Cùng số cột và (cùng văn bản hàng tiêu đề hoặc ít nhất 1 bảng có header)
    if let (Some(r1), Some(r2)) = (t1.rows.first(), t2.rows.first()) {
        let h1 = normalize_row_signature(r1);
        let h2 = normalize_row_signature(r2);
        if !h1.is_empty() && h1 == h2 {
            return true;
        }
    }
    t1.grid_cols.len() >= 2 && (t1.header_rows > 0 || t2.header_rows > 0)
}

/// Ghép toàn bộ `fragments` theo thứ tự Bước 3 thành `ComposedDocument` và chuẩn hóa (FR-4-N-01..12).
pub fn compose(
    sources: &[SourceDoc],
    fragments: &[Fragment],
    profile: &NormalizationProfile,
) -> Result<ComposedDocument, ComposeError> {
    if fragments.is_empty() {
        return Err(ComposeError::NoFragments);
    }

    let source_map: HashMap<&str, &SourceDoc> =
        sources.iter().map(|s| (s.id.as_str(), s)).collect();

    let mut composed = IrDocument::default();
    let mut fragment_ranges: Vec<FragmentRange> = Vec::with_capacity(fragments.len());
    let mut id_counter: usize = 0;

    for frag in fragments {
        let source = source_map
            .get(frag.source_id.as_str())
            .ok_or_else(|| ComposeError::SourceNotFound(frag.source_id.clone()))?;

        // 1. Lấy các khối của mảnh (ưu tiên bản đã sửa ở Bước 4 nếu có)
        let mut frag_blocks = if let Some(ref edited) = frag.edited_blocks {
            edited.clone()
        } else {
            extract_raw_fragment_blocks(frag, sources)?
        };

        // 2. Cấp lại ListId riêng biệt theo mảnh để đánh số luôn bắt đầu từ 1 (FR-4-N-03)
        let mut list_remap: HashMap<String, String> = HashMap::new();
        for (orig_id, def) in &source.ir.lists {
            let scoped_id = format!("{}-{}", frag.id, orig_id);
            let mut new_def = def.clone();
            new_def.id = scoped_id.clone();
            list_remap.insert(orig_id.clone(), scoped_id.clone());
            composed.lists.insert(scoped_id, new_def);
        }
        for (orig_id, def) in &frag.edited_lists {
            let scoped_id = if orig_id.starts_with(&format!("{}-", frag.id)) {
                orig_id.clone()
            } else {
                format!("{}-{}", frag.id, orig_id)
            };
            let mut new_def = def.clone();
            new_def.id = scoped_id.clone();
            list_remap.insert(orig_id.clone(), scoped_id.clone());
            composed.lists.insert(scoped_id, new_def);
        }

        // 3. Gắn tiền tố F{idx}- cho mọi Block/Row/Cell và remap ListId
        let prefix = format!("{}-", frag.id);
        for block in &mut frag_blocks {
            reprefix_block(block, &prefix, &mut id_counter, &list_remap);
        }

        // 4. Gom assets & equations từ nguồn
        for (aid, asset) in &source.ir.assets {
            composed.assets.insert(aid.clone(), asset.clone());
        }
        for (eq_id, eq_data) in &source.ir.equations {
            composed.equations.insert(eq_id.clone(), eq_data.clone());
        }

        // 5. FR-3-07: Nối bảng liền kề nếu bật `join_with_previous_table`
        let mut range_ids: Vec<String> = Vec::new();
        if frag.join_with_previous_table
            && let (Some(Block::Table(prev_tbl)), Some(Block::Table(curr_tbl))) =
                (composed.blocks.last_mut(), frag_blocks.first())
            && prev_tbl.grid_cols.len() == curr_tbl.grid_cols.len()
        {
            let mut rows_to_append = curr_tbl.rows.clone();
            // Bỏ hàng tiêu đề trùng lặp ở đầu bảng sau
            if let (Some(prev_h), Some(curr_h)) = (prev_tbl.rows.first(), rows_to_append.first())
                && !normalize_row_signature(prev_h).is_empty()
                && normalize_row_signature(prev_h) == normalize_row_signature(curr_h)
            {
                rows_to_append.remove(0);
            }
            prev_tbl.rows.extend(rows_to_append);
            range_ids.push(prev_tbl.id.clone());

            for b in frag_blocks.into_iter().skip(1) {
                range_ids.push(b.id().to_string());
                composed.blocks.push(b);
            }
        } else {
            for b in frag_blocks {
                range_ids.push(b.id().to_string());
                composed.blocks.push(b);
            }
        }

        fragment_ranges.push(FragmentRange {
            fragment_id: frag.id.clone(),
            source_id: frag.source_id.clone(),
            source_name: frag.source_name.clone(),
            block_ids: range_ids,
        });
    }

    // 6. Chạy bộ chuẩn hóa định dạng & khử tài nguyên mồ côi
    let warnings = normalize(&mut composed, profile);

    // 7. Kiểm tra 8 bất biến IR
    if let Err(violations) = composed.validate_invariants() {
        let detail = violations
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join("; ");
        return Err(ComposeError::InvariantViolation(detail));
    }

    Ok(ComposedDocument {
        doc: composed,
        fragment_ranges,
        warnings,
    })
}

/// Trích các khối thô của một mảnh từ `SourceDoc` (chưa gắn tiền tố `F{idx}-`).
pub fn extract_raw_fragment_blocks(
    frag: &Fragment,
    sources: &[SourceDoc],
) -> Result<Vec<Block>, ComposeError> {
    let source = sources
        .iter()
        .find(|s| s.id == frag.source_id)
        .ok_or_else(|| ComposeError::SourceNotFound(frag.source_id.clone()))?;

    let block_map: HashMap<&str, &Block> = source.ir.blocks.iter().map(|b| (b.id(), b)).collect();

    let mut result: Vec<Block> = Vec::new();
    let mut i = 0;

    while i < frag.block_ids.len() {
        let uid = &frag.block_ids[i];
        if let Some((table_id, group_str)) = uid.split_once(":G") {
            // Gom tất cả các cụm hàng liên tiếp thuộc cùng một bảng `table_id`
            let mut group_indices = Vec::new();
            if let Ok(g_idx) = group_str.parse::<usize>() {
                group_indices.push(g_idx);
            }
            let mut j = i + 1;
            while j < frag.block_ids.len() {
                if let Some((next_tid, next_g)) = frag.block_ids[j].split_once(":G")
                    && next_tid == table_id
                    && let Ok(g_idx) = next_g.parse::<usize>()
                {
                    group_indices.push(g_idx);
                    j += 1;
                } else {
                    break;
                }
            }

            if let Some(Block::Table(orig_table)) = block_map.get(table_id) {
                let groups = compute_atomic_row_groups(orig_table);
                let mut selected_rows: Vec<Row> = Vec::new();
                let mut includes_row_zero = false;

                for g_idx in &group_indices {
                    if let Some(range) = groups.get(*g_idx) {
                        if *range.start() == 0 {
                            includes_row_zero = true;
                        }
                        for r_idx in range.clone() {
                            if let Some(row) = orig_table.rows.get(r_idx) {
                                selected_rows.push(row.clone());
                            }
                        }
                    }
                }

                // FR-2-12: Nếu bật include_table_header và chưa bao gồm hàng đầu, chèn 0..header_rows
                let mut header_count = 0u32;
                if includes_row_zero {
                    header_count = orig_table.header_rows.min(selected_rows.len() as u32);
                } else if frag.include_table_header && orig_table.header_rows > 0 {
                    let h_n = (orig_table.header_rows as usize).min(orig_table.rows.len());
                    let mut prefixed: Vec<Row> = orig_table.rows[..h_n].to_vec();
                    prefixed.extend(selected_rows);
                    selected_rows = prefixed;
                    header_count = h_n as u32;
                }

                if !selected_rows.is_empty() {
                    result.push(Block::Table(Table {
                        id: orig_table.id.clone(),
                        grid_cols: orig_table.grid_cols.clone(),
                        header_rows: header_count,
                        rows: selected_rows,
                    }));
                }
            }
            i = j;
        } else {
            if let Some(block) = block_map.get(uid.as_str()) {
                result.push((*block).clone());
            }
            i += 1;
        }
    }

    Ok(result)
}

fn summarize_fragment(
    source: &SourceDoc,
    block_ids: &[String],
    include_header: bool,
) -> (String, String) {
    let temp = Fragment {
        id: "TMP".to_string(),
        source_id: source.id.clone(),
        source_name: source.file_name.clone(),
        block_ids: block_ids.to_vec(),
        include_table_header: include_header,
        join_with_previous_table: false,
        preview_text: String::new(),
        content_kind: String::new(),
        edited_blocks: None,
        edited_lists: BTreeMap::new(),
        edits: Vec::new(),
    };
    let blocks =
        extract_raw_fragment_blocks(&temp, std::slice::from_ref(source)).unwrap_or_default();

    let kind = if blocks.len() == 1 {
        match &blocks[0] {
            Block::Paragraph(_) => "Đoạn văn".to_string(),
            Block::Table(t) => format!("Bảng {} cột – {} hàng", t.grid_cols.len(), t.rows.len()),
            Block::Image(_) => "Hình ảnh".to_string(),
            Block::Equation(_) => "Công thức".to_string(),
            Block::Placeholder(_) => "Đối tượng đặc biệt".to_string(),
            Block::PageBreak { .. } => "Ngắt trang".to_string(),
        }
    } else {
        let has_table = blocks.iter().any(|b| matches!(b, Block::Table(_)));
        let has_img = blocks.iter().any(|b| matches!(b, Block::Image(_)));
        if has_table {
            format!("{} khối (có bảng)", blocks.len())
        } else if has_img {
            format!("{} khối (có hình ảnh)", blocks.len())
        } else {
            format!("{} đoạn văn", blocks.len())
        }
    };

    let full_text: String = blocks
        .iter()
        .map(block_plain_text)
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    let preview = if full_text.is_empty() {
        format!("[{kind}]")
    } else if full_text.chars().count() > 160 {
        let truncated: String = full_text.chars().take(160).collect();
        format!("{truncated}…")
    } else {
        full_text
    };

    (preview, kind)
}

fn reprefix_block(
    block: &mut Block,
    prefix: &str,
    counter: &mut usize,
    list_remap: &HashMap<String, String>,
) {
    *counter += 1;
    let seq = *counter;
    match block {
        Block::Paragraph(p) => {
            p.id = make_scoped_id(prefix, &p.id, seq);
            if let Some(lref) = &mut p.list
                && let Some(mapped) = list_remap.get(&lref.list_id)
            {
                lref.list_id = mapped.clone();
            }
        }
        Block::Table(t) => {
            t.id = make_scoped_id(prefix, &t.id, seq);
            for (r_idx, row) in t.rows.iter_mut().enumerate() {
                row.id = format!("{}-R{r_idx}", t.id);
                for (c_idx, cell) in row.cells.iter_mut().enumerate() {
                    reprefix_cell(cell, &row.id, c_idx, prefix, counter, list_remap);
                }
            }
        }
        Block::Image(img) => {
            img.id = make_scoped_id(prefix, &img.id, seq);
        }
        Block::Equation(eq) => {
            eq.id = make_scoped_id(prefix, &eq.id, seq);
        }
        Block::PageBreak { id } => {
            *id = make_scoped_id(prefix, id, seq);
        }
        Block::Placeholder(ph) => {
            ph.id = make_scoped_id(prefix, &ph.id, seq);
        }
    }
}

fn reprefix_cell(
    cell: &mut Cell,
    row_id: &str,
    c_idx: usize,
    prefix: &str,
    counter: &mut usize,
    list_remap: &HashMap<String, String>,
) {
    cell.id = format!("{row_id}-C{c_idx}");
    for b in &mut cell.blocks {
        reprefix_block(b, prefix, counter, list_remap);
    }
}

fn make_scoped_id(prefix: &str, orig: &str, seq: usize) -> String {
    if orig.starts_with(prefix) {
        orig.to_string()
    } else {
        format!("{prefix}K{seq:04}")
    }
}

fn normalize_row_signature(row: &Row) -> String {
    row.cells
        .iter()
        .map(|c| {
            c.blocks
                .iter()
                .map(block_plain_text)
                .collect::<Vec<_>>()
                .join(" ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        })
        .collect::<Vec<_>>()
        .join("|")
}

/// Tính mã băm SHA-256 của danh sách khối (dùng để kiểm tra bất biến V-13 / EditRecord).
pub fn hash_blocks(blocks: &[Block]) -> String {
    let json = serde_json::to_vec(blocks).unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(&json);
    format!("sha256:{}", hex::encode(hasher.finalize()))
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use ir::{Align, Inline, Marks, ParaRole, Paragraph, VAlign, VMerge};

    use super::*;

    fn make_para(id: &str, text: &str) -> Block {
        Block::Paragraph(Paragraph {
            id: id.to_string(),
            role: ParaRole::Normal,
            align: Align::Left,
            list: None,
            inlines: vec![Inline::Text {
                text: text.to_string(),
                marks: Marks::default(),
            }],
            origin: None,
        })
    }

    fn make_cell(id: &str, text: &str, vm: VMerge) -> Cell {
        Cell {
            id: id.to_string(),
            grid_span: 1,
            v_merge: vm,
            v_align: VAlign::Top,
            shading: None,
            blocks: vec![make_para(&format!("{id}-p"), text)],
        }
    }

    fn make_source(id: &str, table_id: &str, row_text: &str) -> SourceDoc {
        SourceDoc {
            id: id.to_string(),
            file_name: format!("{id}.docx"),
            original_path: format!("{id}.docx"),
            sha256: "abc".to_string(),
            snapshot_path: format!("{id}.docx"),
            estimated_pages: 1,
            warnings: vec![],
            ir: IrDocument {
                blocks: vec![
                    make_para(&format!("{id}-B1"), &format!("Intro from {id}")),
                    Block::Table(Table {
                        id: table_id.to_string(),
                        grid_cols: vec![5000, 5000],
                        header_rows: 1,
                        rows: vec![
                            Row {
                                id: format!("{table_id}-R0"),
                                cells: vec![
                                    make_cell("h0", "Teacher", VMerge::None),
                                    make_cell("h1", "Students", VMerge::None),
                                ],
                                cant_split: true,
                            },
                            Row {
                                id: format!("{table_id}-R1"),
                                cells: vec![
                                    make_cell("b0", row_text, VMerge::None),
                                    make_cell("b1", "Ss listen", VMerge::None),
                                ],
                                cant_split: false,
                            },
                        ],
                    }),
                ],
                ..IrDocument::default()
            },
        }
    }

    #[test]
    fn compose_inserts_table_header_and_joins_adjacent_tables() {
        let s1 = make_source("S1", "S1-T1", "Activity from S1");
        let s2 = make_source("S2", "S2-T1", "Activity from S2");
        let sources = vec![s1.clone(), s2.clone()];

        let mut seq = 0;
        let mut frags1 = build_fragments_for_source(&s1, &["S1-T1:G1".to_string()], &[], &mut seq);
        let mut frags2 = build_fragments_for_source(&s2, &["S2-T1:G1".to_string()], &[], &mut seq);

        assert!(can_join_adjacent_tables(&frags1[0], &frags2[0], &sources));
        frags2[0].join_with_previous_table = true;

        let all_frags = vec![frags1.remove(0), frags2.remove(0)];
        let composed =
            compose(&sources, &all_frags, &NormalizationProfile::default()).expect("compose ok");

        assert_eq!(composed.doc.validate_invariants(), Ok(()));
        // Hai bảng cùng tiêu đề được nối thành 1 bảng duy nhất có 1 hàng tiêu đề + 2 hàng nội dung = 3 hàng
        assert_eq!(composed.doc.blocks.len(), 1);
        if let Block::Table(t) = &composed.doc.blocks[0] {
            assert_eq!(t.rows.len(), 3);
            assert_eq!(t.header_rows, 1);
        } else {
            panic!("Expected joined table");
        }
    }
}
