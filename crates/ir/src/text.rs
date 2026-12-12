use std::collections::BTreeSet;

use crate::model::{Block, Inline, IrDocument, ParaRole, Paragraph};

/// Loại bỏ ký tự điều khiển không hợp lệ (ngoài `\t`, `\n`) theo INV-08.
pub fn sanitize_text_inv08(s: &str) -> String {
    s.chars()
        .filter(|&c| !c.is_control() || c == '\t' || c == '\n')
        .collect()
}

/// Trích văn bản thuần từ danh sách `Inline`.
pub fn inlines_plain_text(inlines: &[Inline]) -> String {
    let mut out = String::new();
    append_inlines_text(inlines, &mut out);
    out
}

fn append_inlines_text(inlines: &[Inline], out: &mut String) {
    for inline in inlines {
        match inline {
            Inline::Text { text, .. } => out.push_str(text),
            Inline::LineBreak => out.push('\n'),
            Inline::Tab => out.push('\t'),
            Inline::Link { children, .. } => append_inlines_text(children, out),
            Inline::Symbol { char_code, .. } => {
                if let Some(ch) = char::from_u32(u32::from(*char_code)) {
                    out.push(ch);
                }
            }
            Inline::InlineImage { .. } | Inline::InlineEquation { .. } => {}
        }
    }
}

/// Trích văn bản thuần từ một `Block`.
pub fn block_plain_text(block: &Block) -> String {
    let mut out = String::new();
    append_block_text(block, &mut out);
    out
}

fn append_block_text(block: &Block, out: &mut String) {
    match block {
        Block::Paragraph(p) => {
            append_inlines_text(&p.inlines, out);
        }
        Block::Table(t) => {
            for (r_idx, row) in t.rows.iter().enumerate() {
                if r_idx > 0 {
                    out.push('\n');
                }
                for (c_idx, cell) in row.cells.iter().enumerate() {
                    if c_idx > 0 {
                        out.push('\t');
                    }
                    for (b_idx, b) in cell.blocks.iter().enumerate() {
                        if b_idx > 0 {
                            out.push('\n');
                        }
                        append_block_text(b, out);
                    }
                }
            }
        }
        Block::Equation(eq) => {
            out.push_str(&eq.linear_text);
        }
        Block::Placeholder(ph) => {
            out.push_str(&ph.text_extract);
        }
        Block::Image(_) | Block::PageBreak { .. } => {}
    }
}

/// Trích toàn bộ văn bản thuần của danh sách `Block`.
pub fn blocks_plain_text(blocks: &[Block]) -> String {
    let mut out = String::new();
    for (idx, block) in blocks.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        append_block_text(block, &mut out);
    }
    out
}

/// Thống kê nhanh của một `IrDocument` (dùng cho CLI & đối chiếu sau khi xuất FR-4-E-06).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DocumentStats {
    pub top_level_blocks: usize,
    pub total_paragraphs: usize,
    pub total_tables: usize,
    pub total_images: usize,
    pub total_equations: usize,
    pub total_placeholders: usize,
    pub total_non_whitespace_chars: usize,
}

impl IrDocument {
    /// Trích toàn bộ văn bản thuần của tài liệu.
    pub fn plain_text(&self) -> String {
        blocks_plain_text(&self.blocks)
    }

    /// Tính thống kê cấu trúc tài liệu.
    pub fn stats(&self) -> DocumentStats {
        let mut stats = DocumentStats {
            top_level_blocks: self.blocks.len(),
            ..DocumentStats::default()
        };
        collect_stats(&self.blocks, &mut stats);
        stats
    }

    /// Tập các `AssetId`, `EqId`, `ListId` thực sự được tham chiếu trong `blocks`.
    pub fn referenced_resources(&self) -> (BTreeSet<String>, BTreeSet<String>, BTreeSet<String>) {
        let mut assets = BTreeSet::new();
        let mut equations = BTreeSet::new();
        let mut lists = BTreeSet::new();
        collect_refs(&self.blocks, &mut assets, &mut equations, &mut lists);
        (assets, equations, lists)
    }

    /// Xóa các `assets`, `equations`, `lists` mồ côi không được tham chiếu (INV-04).
    pub fn prune_orphan_resources(&mut self) {
        let (used_assets, used_eqs, used_lists) = self.referenced_resources();
        self.assets.retain(|k, _| used_assets.contains(k));
        self.equations.retain(|k, _| used_eqs.contains(k));
        self.lists.retain(|k, _| used_lists.contains(k));
    }
}

fn collect_stats(blocks: &[Block], stats: &mut DocumentStats) {
    for block in blocks {
        match block {
            Block::Paragraph(p) => {
                stats.total_paragraphs += 1;
                collect_inline_stats(&p.inlines, stats);
            }
            Block::Table(t) => {
                stats.total_tables += 1;
                for row in &t.rows {
                    for cell in &row.cells {
                        collect_stats(&cell.blocks, stats);
                    }
                }
            }
            Block::Image(_) => {
                stats.total_images += 1;
            }
            Block::Equation(eq) => {
                stats.total_equations += 1;
                stats.total_non_whitespace_chars += eq
                    .linear_text
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .count();
            }
            Block::Placeholder(ph) => {
                stats.total_placeholders += 1;
                stats.total_non_whitespace_chars += ph
                    .text_extract
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .count();
            }
            Block::PageBreak { .. } => {}
        }
    }
}

fn collect_inline_stats(inlines: &[Inline], stats: &mut DocumentStats) {
    for inline in inlines {
        match inline {
            Inline::Text { text, .. } => {
                stats.total_non_whitespace_chars +=
                    text.chars().filter(|c| !c.is_whitespace()).count();
            }
            Inline::InlineImage { .. } => {
                stats.total_images += 1;
            }
            Inline::InlineEquation { .. } => {
                stats.total_equations += 1;
            }
            Inline::Link { children, .. } => {
                collect_inline_stats(children, stats);
            }
            Inline::Symbol { .. } => {
                stats.total_non_whitespace_chars += 1;
            }
            Inline::LineBreak | Inline::Tab => {}
        }
    }
}

fn collect_refs(
    blocks: &[Block],
    assets: &mut BTreeSet<String>,
    equations: &mut BTreeSet<String>,
    lists: &mut BTreeSet<String>,
) {
    for block in blocks {
        match block {
            Block::Paragraph(p) => {
                if let Some(l) = &p.list {
                    lists.insert(l.list_id.clone());
                }
                collect_inline_refs(&p.inlines, assets, equations);
            }
            Block::Table(t) => {
                for row in &t.rows {
                    for cell in &row.cells {
                        collect_refs(&cell.blocks, assets, equations, lists);
                    }
                }
            }
            Block::Image(img) => {
                assets.insert(img.asset_id.clone());
            }
            Block::Equation(eq) => {
                equations.insert(eq.eq_id.clone());
            }
            Block::PageBreak { .. } | Block::Placeholder(_) => {}
        }
    }
}

fn collect_inline_refs(
    inlines: &[Inline],
    assets: &mut BTreeSet<String>,
    equations: &mut BTreeSet<String>,
) {
    for inline in inlines {
        match inline {
            Inline::InlineImage { asset_id, .. } => {
                assets.insert(asset_id.clone());
            }
            Inline::InlineEquation { eq_id } => {
                equations.insert(eq_id.clone());
            }
            Inline::Link { children, .. } => {
                collect_inline_refs(children, assets, equations);
            }
            Inline::Text { .. } | Inline::LineBreak | Inline::Tab | Inline::Symbol { .. } => {}
        }
    }
}

/// Nhận diện đoạn có phải tiêu đề mục giáo án theo SRS Mục 4.4 (FR-2-11).
pub fn is_section_heading(p: &Paragraph) -> bool {
    if matches!(
        p.role,
        ParaRole::Title | ParaRole::Heading1 | ParaRole::Heading2 | ParaRole::Heading3
    ) {
        return true;
    }

    let text = inlines_plain_text(&p.inlines);
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 80 {
        return false;
    }

    let all_non_empty_bold = {
        let mut saw_text = false;
        let mut all_bold = true;
        for inline in &p.inlines {
            if let Inline::Text { text, marks } = inline
                && !text.trim().is_empty()
            {
                saw_text = true;
                if !marks.bold {
                    all_bold = false;
                    break;
                }
            }
        }
        saw_text && all_bold
    };

    if !all_non_empty_bold {
        return false;
    }

    let lower = trimmed.to_lowercase();
    let keywords = [
        "warm-up",
        "warm up",
        "warmup",
        "activity ",
        "presentation",
        "practice",
        "production",
        "wrap-up",
        "wrap up",
        "wrapup",
        "homework",
        "objectives",
        "procedures",
        "consolidation",
        "unit ",
        "lesson ",
        "period ",
    ];
    if keywords
        .iter()
        .any(|kw| lower.starts_with(kw) || lower.contains(kw))
    {
        return true;
    }

    // Mẫu số La Mã: I. / II. / III. / IV. / V. / VI.
    let roman_prefixes = ["i. ", "ii. ", "iii. ", "iv. ", "v. ", "vi. "];
    if roman_prefixes.iter().any(|rp| lower.starts_with(rp)) {
        return true;
    }

    // Mẫu số Ả Rập đầu dòng: "1. ", "2. "
    let bytes = trimmed.as_bytes();
    let mut idx = 0;
    while idx < bytes.len() && bytes[idx].is_ascii_digit() {
        idx += 1;
    }
    idx > 0 && idx + 1 < bytes.len() && bytes[idx] == b'.' && bytes[idx + 1] == b' '
}

/// Cấp tiêu đề (nhỏ hơn = cấp cao hơn) dùng cho nút "Chọn cả mục này" (FR-2-11).
pub fn section_heading_level(p: &Paragraph) -> Option<u8> {
    match p.role {
        ParaRole::Title => Some(0),
        ParaRole::Heading1 => Some(1),
        ParaRole::Heading2 => Some(2),
        ParaRole::Heading3 => Some(3),
        ParaRole::Normal => {
            if is_section_heading(p) {
                let text = inlines_plain_text(&p.inlines);
                let lower = text.trim().to_lowercase();
                if ["i. ", "ii. ", "iii. ", "iv. ", "v. ", "vi. "]
                    .iter()
                    .any(|rp| lower.starts_with(rp))
                    || lower.starts_with("unit ")
                {
                    Some(1)
                } else {
                    Some(2)
                }
            } else {
                None
            }
        }
    }
}
