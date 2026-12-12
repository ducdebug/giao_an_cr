use std::collections::{BTreeMap, HashMap, HashSet};

use composer::hash_blocks;
use ir::{
    Align, Block, Cell, EquationBlock, EquationData, HighlightColor, ImageBlock, Inline, ListDef,
    ListFormat, ListId, ListLevel, ListRef, Marks, ParaRole, Paragraph, Row, Table, VAlign, VMerge,
    block_plain_text, sanitize_text_inv08,
};

use crate::schema::{
    AI_SCHEMA_VERSION, AiBlock, AiCell, AiConstraints, AiContextItem, AiFixRequest, AiInline,
    AiListRef, AiParagraph, AiRegion, AiRow, AiTable, IssueType,
};

pub const MAX_REGION_BLOCKS: usize = 30;
pub const MAX_REGION_CHARS: usize = 20_000;

#[derive(Debug, Clone)]
pub struct OriginalImage {
    pub asset_id: String,
    pub width_emu: u64,
    pub height_emu: u64,
    pub alt: Option<String>,
}

#[derive(Debug, Clone)]
pub struct OriginalEquation {
    pub eq_id: String,
    pub omml: String,
    pub linear_text: String,
}

#[derive(Debug, Clone, Default)]
pub struct PlaceholderMap {
    pub images: HashMap<String, OriginalImage>,
    pub equations: HashMap<String, OriginalEquation>,
    pub sent_ids: HashSet<String>,
    pub sent_urls: HashSet<String>,
    pub must_keep_refs: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PreparedSlice {
    pub request: AiFixRequest,
    pub request_json: String,
    pub placeholders: PlaceholderMap,
    pub before_outside_hash: String,
    pub region_start: usize,
    pub region_end: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum SliceError {
    #[error("Vùng chọn rỗng")]
    EmptyRegion,

    #[error("Vùng chọn vượt quá giới hạn ({blocks} khối > 30 hoặc {chars} ký tự > 20.000)")]
    RegionTooLarge { blocks: usize, chars: usize },

    #[error("Lỗi tuần tự hóa yêu cầu AI: {0}")]
    Serialize(#[from] serde_json::Error),
}

/// Cắt lát vùng chọn từ danh sách khối của mảnh, thay ảnh/công thức thành placeholder (`IMG_*`/`EQ_*`),
/// trích 2 khối ngữ cảnh trước/sau và tính `before_outside_hash` (AI-P-01..05).
pub fn build_region_slice(
    fragment_blocks: &[Block],
    region_start: usize,
    region_end_inclusive: usize,
    lists: &BTreeMap<ListId, ListDef>,
    equations: &BTreeMap<String, EquationData>,
    issue_types: Vec<IssueType>,
    user_note: String,
) -> Result<PreparedSlice, SliceError> {
    if fragment_blocks.is_empty()
        || region_start > region_end_inclusive
        || region_end_inclusive >= fragment_blocks.len()
    {
        return Err(SliceError::EmptyRegion);
    }

    let slice_blocks = &fragment_blocks[region_start..=region_end_inclusive];
    let total_chars: usize = slice_blocks
        .iter()
        .map(|b| block_plain_text(b).chars().count())
        .sum();

    if slice_blocks.len() > MAX_REGION_BLOCKS || total_chars > MAX_REGION_CHARS {
        return Err(SliceError::RegionTooLarge {
            blocks: slice_blocks.len(),
            chars: total_chars,
        });
    }

    // Mã băm toàn bộ các khối ngoài vùng chọn (V-13)
    let mut outside = Vec::new();
    outside.extend_from_slice(&fragment_blocks[..region_start]);
    outside.extend_from_slice(&fragment_blocks[region_end_inclusive + 1..]);
    let before_outside_hash = hash_blocks(&outside);

    // Ngữ cảnh chỉ đọc: tối đa 2 khối trước và 2 khối sau (chỉ văn bản)
    let ctx_before_start = region_start.saturating_sub(2);
    let context_before = fragment_blocks[ctx_before_start..region_start]
        .iter()
        .map(block_to_context_item)
        .collect();
    let ctx_after_end = (region_end_inclusive + 3).min(fragment_blocks.len());
    let context_after = fragment_blocks[region_end_inclusive + 1..ctx_after_end]
        .iter()
        .map(block_to_context_item)
        .collect();

    let mut placeholders = PlaceholderMap::default();
    let mut img_seq = 0usize;
    let mut eq_seq = 0usize;

    let ai_blocks: Vec<AiBlock> = slice_blocks
        .iter()
        .filter_map(|b| {
            ir_block_to_ai(
                b,
                lists,
                equations,
                &mut placeholders,
                &mut img_seq,
                &mut eq_seq,
            )
        })
        .collect();

    let preserve_text = !issue_types.contains(&IssueType::GarbledFont);
    let request = AiFixRequest {
        schema_version: AI_SCHEMA_VERSION.to_string(),
        task: "fix_region".to_string(),
        locale: "vi-VN".to_string(),
        issue_types,
        user_note: user_note.chars().take(300).collect(),
        constraints: AiConstraints {
            preserve_text,
            allowed_block_types: vec![
                "paragraph".to_string(),
                "table".to_string(),
                "image_ref".to_string(),
                "equation_ref".to_string(),
                "page_break".to_string(),
            ],
            allowed_marks: vec![
                "bold".to_string(),
                "italic".to_string(),
                "underline".to_string(),
                "strike".to_string(),
                "superscript".to_string(),
                "subscript".to_string(),
                "highlight".to_string(),
            ],
            max_table_depth: 2,
            must_keep_refs: placeholders.must_keep_refs.clone(),
        },
        context_before,
        region: AiRegion { blocks: ai_blocks },
        context_after,
    };

    let request_json = serde_json::to_string(&request)?;
    Ok(PreparedSlice {
        request,
        request_json,
        placeholders,
        before_outside_hash,
        region_start,
        region_end: region_end_inclusive,
    })
}

fn block_to_context_item(block: &Block) -> AiContextItem {
    let (kind, role) = match block {
        Block::Paragraph(p) => ("paragraph", role_to_str(p.role)),
        Block::Table(_) => ("table", "normal"),
        Block::Image(_) => ("image", "normal"),
        Block::Equation(_) => ("equation", "normal"),
        Block::PageBreak { .. } => ("page_break", "normal"),
        Block::Placeholder(_) => ("placeholder", "normal"),
    };
    AiContextItem {
        kind: kind.to_string(),
        role: role.to_string(),
        text: block_plain_text(block).chars().take(300).collect(),
    }
}

fn ir_block_to_ai(
    block: &Block,
    lists: &BTreeMap<ListId, ListDef>,
    equations: &BTreeMap<String, EquationData>,
    ph: &mut PlaceholderMap,
    img_seq: &mut usize,
    eq_seq: &mut usize,
) -> Option<AiBlock> {
    ph.sent_ids.insert(block.id().to_string());
    match block {
        Block::Paragraph(p) => {
            let list = p.list.as_ref().and_then(|lr| {
                let def = lists.get(&lr.list_id)?;
                let lvl = def.levels.get(lr.level as usize)?;
                Some(AiListRef {
                    format: list_fmt_to_str(lvl.format).to_string(),
                    level: lr.level,
                })
            });
            let inlines = p
                .inlines
                .iter()
                .filter_map(|i| ir_inline_to_ai(i, equations, ph, img_seq, eq_seq))
                .collect();
            Some(AiBlock::Paragraph(AiParagraph {
                id: Some(p.id.clone()),
                role: role_to_str(p.role).to_string(),
                align: align_to_str(p.align).to_string(),
                list,
                inlines,
            }))
        }
        Block::Table(t) => {
            let rows = t
                .rows
                .iter()
                .map(|r| {
                    ph.sent_ids.insert(r.id.clone());
                    let cells = r
                        .cells
                        .iter()
                        .map(|c| {
                            ph.sent_ids.insert(c.id.clone());
                            let blocks = c
                                .blocks
                                .iter()
                                .filter_map(|cb| {
                                    ir_block_to_ai(cb, lists, equations, ph, img_seq, eq_seq)
                                })
                                .collect();
                            AiCell {
                                id: Some(c.id.clone()),
                                grid_span: c.grid_span,
                                v_merge: vmerge_to_str(c.v_merge).to_string(),
                                blocks,
                            }
                        })
                        .collect();
                    AiRow {
                        id: Some(r.id.clone()),
                        cells,
                    }
                })
                .collect();
            Some(AiBlock::Table(AiTable {
                id: Some(t.id.clone()),
                grid_cols: t.grid_cols.clone(),
                header_rows: t.header_rows,
                rows,
            }))
        }
        Block::Image(img) => {
            *img_seq += 1;
            let ref_id = format!("IMG_{}", *img_seq);
            ph.images.insert(
                ref_id.clone(),
                OriginalImage {
                    asset_id: img.asset_id.clone(),
                    width_emu: img.width_emu,
                    height_emu: img.height_emu,
                    alt: img.alt.clone(),
                },
            );
            ph.must_keep_refs.push(ref_id.clone());
            Some(AiBlock::ImageRef {
                id: Some(img.id.clone()),
                ref_id,
            })
        }
        Block::Equation(eq) => {
            *eq_seq += 1;
            let ref_id = format!("EQ_{}", *eq_seq);
            ph.equations.insert(
                ref_id.clone(),
                OriginalEquation {
                    eq_id: eq.eq_id.clone(),
                    omml: eq.omml.clone(),
                    linear_text: eq.linear_text.clone(),
                },
            );
            ph.must_keep_refs.push(ref_id.clone());
            Some(AiBlock::EquationRef {
                id: Some(eq.id.clone()),
                ref_id,
            })
        }
        Block::PageBreak { id } => Some(AiBlock::PageBreak {
            id: Some(id.clone()),
        }),
        Block::Placeholder(pl) => Some(AiBlock::Paragraph(AiParagraph {
            id: Some(pl.id.clone()),
            role: "normal".to_string(),
            align: "left".to_string(),
            list: None,
            inlines: vec![AiInline::Text {
                text: pl.text_extract.clone(),
                marks: vec!["italic".to_string()],
            }],
        })),
    }
}

fn ir_inline_to_ai(
    inline: &Inline,
    equations: &BTreeMap<String, EquationData>,
    ph: &mut PlaceholderMap,
    img_seq: &mut usize,
    eq_seq: &mut usize,
) -> Option<AiInline> {
    match inline {
        Inline::Text { text, marks } => Some(AiInline::Text {
            text: text.clone(),
            marks: marks_to_vec(marks),
        }),
        Inline::LineBreak => Some(AiInline::LineBreak),
        Inline::Tab => Some(AiInline::Tab),
        Inline::InlineImage {
            asset_id,
            width_emu,
            height_emu,
            alt,
        } => {
            *img_seq += 1;
            let ref_id = format!("IMG_{}", *img_seq);
            ph.images.insert(
                ref_id.clone(),
                OriginalImage {
                    asset_id: asset_id.clone(),
                    width_emu: *width_emu,
                    height_emu: *height_emu,
                    alt: alt.clone(),
                },
            );
            ph.must_keep_refs.push(ref_id.clone());
            Some(AiInline::ImageRef { ref_id })
        }
        Inline::InlineEquation { eq_id } => {
            *eq_seq += 1;
            let ref_id = format!("EQ_{}", *eq_seq);
            let (omml, linear) = equations
                .get(eq_id)
                .map(|e| (e.omml.clone(), e.linear_text.clone()))
                .unwrap_or_default();
            ph.equations.insert(
                ref_id.clone(),
                OriginalEquation {
                    eq_id: eq_id.clone(),
                    omml,
                    linear_text: linear.clone(),
                },
            );
            ph.must_keep_refs.push(ref_id.clone());
            Some(AiInline::EquationRef {
                ref_id,
                linear_text: Some(linear),
            })
        }
        Inline::Link { url, children } => {
            ph.sent_urls.insert(url.clone());
            let mapped = children
                .iter()
                .filter_map(|c| ir_inline_to_ai(c, equations, ph, img_seq, eq_seq))
                .collect();
            Some(AiInline::Link {
                url: url.clone(),
                children: mapped,
            })
        }
        Inline::Symbol { char_code, .. } => {
            let text = char::from_u32(u32::from(*char_code))
                .map(|c| c.to_string())
                .unwrap_or_default();
            Some(AiInline::Text {
                text,
                marks: vec![],
            })
        }
    }
}

/// Khôi phục `Vec<AiBlock>` đã kiểm duyệt thành `Vec<Block>` IR (khôi phục ảnh & công thức gốc).
pub fn restore_ai_blocks(
    ai_blocks: &[AiBlock],
    ph: &PlaceholderMap,
    lists: &mut BTreeMap<ListId, ListDef>,
    id_prefix: &str,
) -> Result<Vec<Block>, String> {
    let mut seq = 0usize;
    let mut out = Vec::with_capacity(ai_blocks.len());
    for b in ai_blocks {
        out.push(ai_block_to_ir(b, ph, lists, id_prefix, &mut seq)?);
    }
    Ok(out)
}

fn ai_block_to_ir(
    block: &AiBlock,
    ph: &PlaceholderMap,
    lists: &mut BTreeMap<ListId, ListDef>,
    prefix: &str,
    seq: &mut usize,
) -> Result<Block, String> {
    *seq += 1;
    let alloc_id = |opt: &Option<String>, s: usize| -> String {
        opt.clone()
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| format!("{prefix}AI{s:04}"))
    };

    match block {
        AiBlock::Paragraph(p) => {
            let id = alloc_id(&p.id, *seq);
            let list = p.list.as_ref().map(|al| {
                let fmt = str_to_list_fmt(&al.format);
                let list_id = format!("{prefix}L-AI-{:?}", fmt);
                lists.entry(list_id.clone()).or_insert_with(|| ListDef {
                    id: list_id.clone(),
                    levels: (0..=8)
                        .map(|_| ListLevel {
                            format: fmt,
                            bullet_char: if fmt == ListFormat::Bullet {
                                Some('•')
                            } else {
                                None
                            },
                            start: 1,
                        })
                        .collect(),
                });
                ListRef {
                    list_id,
                    level: al.level.min(8),
                }
            });
            let mut inlines = Vec::with_capacity(p.inlines.len());
            for il in &p.inlines {
                inlines.push(ai_inline_to_ir(il, ph)?);
            }
            Ok(Block::Paragraph(Paragraph {
                id,
                role: str_to_role(&p.role),
                align: str_to_align(&p.align),
                list,
                inlines,
                origin: None,
            }))
        }
        AiBlock::Table(t) => {
            let tid = alloc_id(&t.id, *seq);
            let mut rows = Vec::with_capacity(t.rows.len());
            for (r_idx, r) in t.rows.iter().enumerate() {
                *seq += 1;
                let rid =
                    r.id.clone()
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| format!("{tid}-R{r_idx}"));
                let mut cells = Vec::with_capacity(r.cells.len());
                for (c_idx, c) in r.cells.iter().enumerate() {
                    *seq += 1;
                    let cid =
                        c.id.clone()
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| format!("{rid}-C{c_idx}"));
                    let mut cblocks = Vec::with_capacity(c.blocks.len());
                    for cb in &c.blocks {
                        cblocks.push(ai_block_to_ir(cb, ph, lists, prefix, seq)?);
                    }
                    cells.push(Cell {
                        id: cid,
                        grid_span: c.grid_span,
                        v_merge: str_to_vmerge(&c.v_merge),
                        v_align: VAlign::Top,
                        shading: None,
                        blocks: cblocks,
                    });
                }
                rows.push(Row {
                    id: rid,
                    cells,
                    cant_split: false,
                });
            }
            Ok(Block::Table(Table {
                id: tid,
                grid_cols: t.grid_cols.clone(),
                header_rows: t.header_rows,
                rows,
            }))
        }
        AiBlock::ImageRef { id, ref_id } => {
            let orig = ph
                .images
                .get(ref_id)
                .ok_or_else(|| format!("V-05: Không tìm thấy ảnh gốc cho '{ref_id}'"))?;
            Ok(Block::Image(ImageBlock {
                id: alloc_id(id, *seq),
                asset_id: orig.asset_id.clone(),
                width_emu: orig.width_emu,
                height_emu: orig.height_emu,
                alt: orig.alt.clone(),
            }))
        }
        AiBlock::EquationRef { id, ref_id } => {
            let orig = ph
                .equations
                .get(ref_id)
                .ok_or_else(|| format!("V-05: Không tìm thấy công thức gốc cho '{ref_id}'"))?;
            Ok(Block::Equation(EquationBlock {
                id: alloc_id(id, *seq),
                eq_id: orig.eq_id.clone(),
                omml: orig.omml.clone(),
                linear_text: orig.linear_text.clone(),
            }))
        }
        AiBlock::PageBreak { id } => Ok(Block::PageBreak {
            id: alloc_id(id, *seq),
        }),
    }
}

fn ai_inline_to_ir(inline: &AiInline, ph: &PlaceholderMap) -> Result<Inline, String> {
    match inline {
        AiInline::Text { text, marks } => Ok(Inline::Text {
            text: sanitize_text_inv08(text),
            marks: vec_to_marks(marks),
        }),
        AiInline::LineBreak => Ok(Inline::LineBreak),
        AiInline::Tab => Ok(Inline::Tab),
        AiInline::ImageRef { ref_id } => {
            let orig = ph
                .images
                .get(ref_id)
                .ok_or_else(|| format!("V-05: Không tìm thấy ảnh inline '{ref_id}'"))?;
            Ok(Inline::InlineImage {
                asset_id: orig.asset_id.clone(),
                width_emu: orig.width_emu,
                height_emu: orig.height_emu,
                alt: orig.alt.clone(),
            })
        }
        AiInline::EquationRef { ref_id, .. } => {
            let orig = ph
                .equations
                .get(ref_id)
                .ok_or_else(|| format!("V-05: Không tìm thấy công thức inline '{ref_id}'"))?;
            Ok(Inline::InlineEquation {
                eq_id: orig.eq_id.clone(),
            })
        }
        AiInline::Link { url, children } => {
            let mut mapped = Vec::with_capacity(children.len());
            for c in children {
                mapped.push(ai_inline_to_ir(c, ph)?);
            }
            Ok(Inline::Link {
                url: url.clone(),
                children: mapped,
            })
        }
    }
}

fn role_to_str(role: ParaRole) -> &'static str {
    match role {
        ParaRole::Normal => "normal",
        ParaRole::Title => "title",
        ParaRole::Heading1 => "heading1",
        ParaRole::Heading2 => "heading2",
        ParaRole::Heading3 => "heading3",
    }
}

fn str_to_role(s: &str) -> ParaRole {
    match s {
        "title" => ParaRole::Title,
        "heading1" => ParaRole::Heading1,
        "heading2" => ParaRole::Heading2,
        "heading3" => ParaRole::Heading3,
        _ => ParaRole::Normal,
    }
}

fn align_to_str(a: Align) -> &'static str {
    match a {
        Align::Left => "left",
        Align::Center => "center",
        Align::Right => "right",
        Align::Justify => "justify",
    }
}

fn str_to_align(s: &str) -> Align {
    match s {
        "center" => Align::Center,
        "right" => Align::Right,
        "justify" => Align::Justify,
        _ => Align::Left,
    }
}

fn vmerge_to_str(v: VMerge) -> &'static str {
    match v {
        VMerge::None => "none",
        VMerge::Restart => "restart",
        VMerge::Continue => "continue",
    }
}

fn str_to_vmerge(s: &str) -> VMerge {
    match s {
        "restart" => VMerge::Restart,
        "continue" => VMerge::Continue,
        _ => VMerge::None,
    }
}

fn list_fmt_to_str(f: ListFormat) -> &'static str {
    match f {
        ListFormat::Decimal => "decimal",
        ListFormat::LowerLetter => "lower_letter",
        ListFormat::UpperLetter => "upper_letter",
        ListFormat::LowerRoman => "lower_roman",
        ListFormat::UpperRoman => "upper_roman",
        ListFormat::Bullet => "bullet",
    }
}

fn str_to_list_fmt(s: &str) -> ListFormat {
    match s {
        "lower_letter" => ListFormat::LowerLetter,
        "upper_letter" => ListFormat::UpperLetter,
        "lower_roman" => ListFormat::LowerRoman,
        "upper_roman" => ListFormat::UpperRoman,
        "bullet" => ListFormat::Bullet,
        _ => ListFormat::Decimal,
    }
}

fn marks_to_vec(m: &Marks) -> Vec<String> {
    let mut v = Vec::new();
    if m.bold {
        v.push("bold".to_string());
    }
    if m.italic {
        v.push("italic".to_string());
    }
    if m.underline {
        v.push("underline".to_string());
    }
    if m.strike {
        v.push("strike".to_string());
    }
    if m.superscript {
        v.push("superscript".to_string());
    }
    if m.subscript {
        v.push("subscript".to_string());
    }
    if m.highlight.is_some() {
        v.push("highlight".to_string());
    }
    v
}

fn vec_to_marks(v: &[String]) -> Marks {
    let mut m = Marks::default();
    for s in v {
        match s.as_str() {
            "bold" => m.bold = true,
            "italic" => m.italic = true,
            "underline" => m.underline = true,
            "strike" => m.strike = true,
            "superscript" => m.superscript = true,
            "subscript" => m.subscript = true,
            "highlight" => m.highlight = Some(HighlightColor::Yellow),
            _ => {}
        }
    }
    m
}
