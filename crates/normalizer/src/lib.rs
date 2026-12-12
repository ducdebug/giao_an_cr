pub mod encoding;
pub mod profile;
pub mod quick_fix;

use ir::{Block, Inline, IrDocument, OriginHint, Table};
use serde::{Deserialize, Serialize};

pub use encoding::{ConversionOutcome, convert_tcvn3_to_unicode, convert_vni_to_unicode};
pub use profile::NormalizationProfile;
pub use quick_fix::{
    LocalFixKind, apply_local_fix, fix_broken_list, fix_fragmented_lines, fix_messy_spacing,
};

/// Cảnh báo nghi lỗi phát hiện sau khi chuẩn hóa (FR-4-N-11).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QualityWarning {
    pub code: String,
    pub block_id: String,
    pub message_vi: String,
}

/// Chuẩn hóa `IrDocument` theo `NormalizationProfile` (thuần cục bộ, xác định — FR-4-N-12).
pub fn normalize(doc: &mut IrDocument, profile: &NormalizationProfile) -> Vec<QualityWarning> {
    let mut warnings = Vec::new();
    let max_w_emu = profile.content_width_emu();
    let max_h_emu = profile.max_image_height_emu();

    if profile.strip_page_breaks {
        doc.blocks.retain(|b| !matches!(b, Block::PageBreak { .. }));
    }

    normalize_blocks(&mut doc.blocks, max_w_emu, max_h_emu, &mut warnings);
    doc.prune_orphan_resources();
    warnings
}

fn normalize_blocks(
    blocks: &mut [Block],
    max_width_emu: u64,
    max_height_emu: u64,
    warnings: &mut Vec<QualityWarning>,
) {
    for block in blocks {
        match block {
            Block::Paragraph(p) => {
                // FR-4-N-09: Chuyển mã TCVN3 / VNI sang Unicode chuẩn
                if matches!(
                    p.origin,
                    Some(OriginHint::LegacyTcvn3 | OriginHint::LegacyVni)
                ) {
                    let is_tcvn3 = p.origin == Some(OriginHint::LegacyTcvn3);
                    let mut all_confident = true;
                    convert_inlines_encoding(&mut p.inlines, is_tcvn3, &mut all_confident);
                    if all_confident {
                        p.origin = Some(OriginHint::LegacyFontConverted);
                    } else {
                        p.origin = Some(OriginHint::LegacyFontUncertain);
                        warnings.push(QualityWarning {
                            code: "EX-17".to_string(),
                            block_id: p.id.clone(),
                            message_vi: "Đoạn chữ dùng bảng mã cũ, máy chưa chắc đã chuyển đúng hết. Cô kiểm tra hoặc nhờ AI sửa nhé.".to_string(),
                        });
                    }
                }

                // FR-4-N-06: Gắn cảnh báo cho nội dung đã chuyển từ TextBox
                if p.origin == Some(OriginHint::TextboxConverted) {
                    warnings.push(QualityWarning {
                        code: "FR-4-N-06".to_string(),
                        block_id: p.id.clone(),
                        message_vi: "Đã chuyển khung chữ (TextBox) thành đoạn văn thường."
                            .to_string(),
                    });
                }

                // FR-4-N-05: Thu nhỏ ảnh inline vượt khung
                scale_inline_images(&mut p.inlines, max_width_emu, max_height_emu);

                // FR-4-N-11: Phát hiện ngắt dòng vụn (>= 3 LineBreak trong một đoạn)
                let lb_count = p
                    .inlines
                    .iter()
                    .filter(|i| matches!(i, Inline::LineBreak))
                    .count();
                if lb_count >= 3 {
                    warnings.push(QualityWarning {
                        code: "FR-4-N-11".to_string(),
                        block_id: p.id.clone(),
                        message_vi: "Đoạn văn có nhiều ngắt dòng thủ công, có thể bị vỡ dòng."
                            .to_string(),
                    });
                }
            }
            Block::Image(img) => {
                let (w, h) =
                    scale_dimensions(img.width_emu, img.height_emu, max_width_emu, max_height_emu);
                img.width_emu = w;
                img.height_emu = h;
            }
            Block::Table(table) => {
                normalize_table(table, max_width_emu, max_height_emu, warnings);
            }
            Block::Placeholder(ph) => {
                warnings.push(QualityWarning {
                    code: "EX-12".to_string(),
                    block_id: ph.id.clone(),
                    message_vi: "Có đối tượng đặc biệt chưa hiển thị trực tiếp được, đã giữ chỗ."
                        .to_string(),
                });
            }
            Block::Equation(_) | Block::PageBreak { .. } => {}
        }
    }
}

fn normalize_table(
    table: &mut Table,
    parent_width_emu: u64,
    max_height_emu: u64,
    warnings: &mut Vec<QualityWarning>,
) {
    // FR-4-N-04: Chuẩn hóa grid_cols về tổng 5000 pct giữ tỉ lệ gốc
    let sum: u64 = table
        .grid_cols
        .iter()
        .map(|&c| u64::from(c.max(1)))
        .sum::<u64>()
        .max(1);
    let mut normalized_cols: Vec<u32> = table
        .grid_cols
        .iter()
        .map(|&c| ((u64::from(c.max(1)) * 5000) / sum).max(1) as u32)
        .collect();
    let cur_sum: u32 = normalized_cols.iter().sum();
    if cur_sum < 5000
        && let Some(last) = normalized_cols.last_mut()
    {
        *last += 5000 - cur_sum;
    }
    table.grid_cols = normalized_cols;

    // EX-18: Bảng > 8 cột → cảnh báo
    if table.grid_cols.len() > 8 {
        warnings.push(QualityWarning {
            code: "EX-18".to_string(),
            block_id: table.id.clone(),
            message_vi: "Bảng nhiều cột nên chữ trong bảng được thu nhỏ một chút.".to_string(),
        });
    }

    // Thu nhỏ ảnh trong từng ô bảng theo độ rộng ước lượng của ô trừ lề (0.2 cm = 72_000 EMU)
    let cell_padding_emu: u64 = 72_000;
    for row in &mut table.rows {
        let mut col_idx = 0usize;
        for cell in &mut row.cells {
            let span = cell.grid_span.max(1) as usize;
            let end = (col_idx + span).min(table.grid_cols.len());
            let pct: u64 = table.grid_cols[col_idx.min(end)..end]
                .iter()
                .map(|&v| u64::from(v))
                .sum::<u64>()
                .max(1);
            let cell_w_emu = ((parent_width_emu * pct) / 5000)
                .saturating_sub(cell_padding_emu)
                .max(360_000);
            normalize_blocks(&mut cell.blocks, cell_w_emu, max_height_emu, warnings);
            col_idx += span;
        }
    }
}

fn convert_inlines_encoding(inlines: &mut [Inline], is_tcvn3: bool, all_confident: &mut bool) {
    for inline in inlines {
        match inline {
            Inline::Text { text, .. } => {
                let res = if is_tcvn3 {
                    convert_tcvn3_to_unicode(text)
                } else {
                    convert_vni_to_unicode(text)
                };
                if res.confident {
                    *text = res.text;
                } else {
                    *all_confident = false;
                }
            }
            Inline::Link { children, .. } => {
                convert_inlines_encoding(children, is_tcvn3, all_confident);
            }
            _ => {}
        }
    }
}

fn scale_inline_images(inlines: &mut [Inline], max_w: u64, max_h: u64) {
    for inline in inlines {
        match inline {
            Inline::InlineImage {
                width_emu,
                height_emu,
                ..
            } => {
                let (w, h) = scale_dimensions(*width_emu, *height_emu, max_w, max_h);
                *width_emu = w;
                *height_emu = h;
            }
            Inline::Link { children, .. } => scale_inline_images(children, max_w, max_h),
            _ => {}
        }
    }
}

/// Thu nhỏ ảnh giữ đúng tỉ lệ gốc khi vượt `max_w` hoặc `max_h` (FR-4-N-05).
pub fn scale_dimensions(w: u64, h: u64, max_w: u64, max_h: u64) -> (u64, u64) {
    if w == 0 || h == 0 {
        return (w.min(max_w), h.min(max_h));
    }
    let scale_w = if w > max_w {
        max_w as f64 / w as f64
    } else {
        1.0
    };
    let scale_h = if h > max_h {
        max_h as f64 / h as f64
    } else {
        1.0
    };
    let scale = scale_w.min(scale_h);
    if scale >= 1.0 {
        (w, h)
    } else {
        (
            ((w as f64) * scale).round().max(1.0) as u64,
            ((h as f64) * scale).round().max(1.0) as u64,
        )
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use std::collections::BTreeMap;

    use ir::{Align, ImageBlock, Marks, ParaRole, Paragraph, inlines_plain_text};

    use super::*;

    #[test]
    fn normalizer_scales_oversized_image_keeping_aspect_ratio() {
        let mut doc = IrDocument {
            blocks: vec![Block::Image(ImageBlock {
                id: "IMG1".to_string(),
                asset_id: "A1".to_string(),
                width_emu: 10_000_000, // > 16 cm (~5.76M EMU)
                height_emu: 5_000_000, // tỉ lệ 2:1
                alt: None,
            })],
            ..IrDocument::default()
        };
        let profile = NormalizationProfile::default();
        normalize(&mut doc, &profile);

        if let Block::Image(img) = &doc.blocks[0] {
            assert!(img.width_emu <= profile.content_width_emu());
            assert!(img.height_emu <= profile.max_image_height_emu());
            let ratio = img.width_emu as f64 / img.height_emu as f64;
            assert!((ratio - 2.0).abs() < 0.01);
        } else {
            panic!("Expected image");
        }
    }

    #[test]
    fn local_quick_fixes_work_offline() {
        let mut lists = BTreeMap::new();
        let mut blocks = vec![
            Block::Paragraph(Paragraph {
                id: "P1".to_string(),
                role: ParaRole::Normal,
                align: Align::Left,
                list: None,
                inlines: vec![
                    Inline::Text {
                        text: "Teacher   asks".to_string(),
                        marks: Marks::default(),
                    },
                    Inline::LineBreak,
                    Inline::Text {
                        text: "students to listen.".to_string(),
                        marks: Marks::default(),
                    },
                ],
                origin: None,
            }),
            Block::Paragraph(Paragraph {
                id: "P-empty".to_string(),
                role: ParaRole::Normal,
                align: Align::Left,
                list: None,
                inlines: vec![],
                origin: None,
            }),
            Block::Paragraph(Paragraph {
                id: "P2".to_string(),
                role: ParaRole::Normal,
                align: Align::Left,
                list: None,
                inlines: vec![Inline::Text {
                    text: "1. Warm up".to_string(),
                    marks: Marks::default(),
                }],
                origin: None,
            }),
            Block::Paragraph(Paragraph {
                id: "P3".to_string(),
                role: ParaRole::Normal,
                align: Align::Left,
                list: None,
                inlines: vec![Inline::Text {
                    text: "2. Practice".to_string(),
                    marks: Marks::default(),
                }],
                origin: None,
            }),
        ];

        assert!(apply_local_fix(
            &mut blocks,
            &mut lists,
            LocalFixKind::FragmentedLines
        ));
        assert!(apply_local_fix(
            &mut blocks,
            &mut lists,
            LocalFixKind::MessySpacing
        ));
        assert!(apply_local_fix(
            &mut blocks,
            &mut lists,
            LocalFixKind::BrokenList
        ));

        assert_eq!(blocks.len(), 3);
        if let Block::Paragraph(p) = &blocks[0] {
            assert_eq!(
                inlines_plain_text(&p.inlines),
                "Teacher asks students to listen."
            );
        }
        if let Block::Paragraph(p) = &blocks[1] {
            assert!(p.list.is_some());
            assert_eq!(inlines_plain_text(&p.inlines), "Warm up");
        }
    }
}
