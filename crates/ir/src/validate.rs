use std::collections::HashSet;

use thiserror::Error;

use crate::model::{AssetId, Block, BlockId, EqId, Inline, IrDocument, ListId, Table, VMerge};

/// Các lỗi vi phạm bất biến IR (SRS Mục 4.2: INV-01..INV-08).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum InvariantViolation {
    #[error("INV-01: Trùng BlockId '{0}'")]
    DuplicateBlockId(BlockId),

    #[error(
        "INV-02: Bảng '{table_id}' hàng {row_idx} có tổng grid_span = {actual}, khác số cột lưới {expected}"
    )]
    GridSpanMismatch {
        table_id: BlockId,
        row_idx: usize,
        actual: u32,
        expected: usize,
    },

    #[error("INV-02: Bảng '{table_id}' có grid_cols rỗng hoặc ô có grid_span == 0")]
    InvalidTableGrid { table_id: BlockId },

    #[error(
        "INV-03: Bảng '{table_id}' hàng {row_idx} cột {col_idx} có v_merge=Continue không khớp ô phía trên"
    )]
    InvalidVMerge {
        table_id: BlockId,
        row_idx: usize,
        col_idx: usize,
    },

    #[error("INV-04: Không tìm thấy asset '{asset_id}' được tham chiếu tại khối '{block_id}'")]
    MissingAsset {
        block_id: BlockId,
        asset_id: AssetId,
    },

    #[error("INV-04: Không tìm thấy công thức '{eq_id}' được tham chiếu tại khối '{block_id}'")]
    MissingEquation { block_id: BlockId, eq_id: EqId },

    #[error("INV-05: Khối '{block_id}' tham chiếu danh sách '{list_id}' cấp {level} không hợp lệ")]
    InvalidListRef {
        block_id: BlockId,
        list_id: ListId,
        level: u8,
    },

    #[error("INV-06: Ô '{cell_id}' trong bảng '{table_id}' không chứa khối nào")]
    EmptyCell { table_id: BlockId, cell_id: BlockId },

    #[error("INV-07: Bảng '{table_id}' vượt quá độ sâu lồng tối đa (depth = {depth} > 2)")]
    TableNestingTooDeep { table_id: BlockId, depth: usize },

    #[error("INV-08: Khối '{block_id}' chứa ký tự điều khiển không hợp lệ U+{code:04X}")]
    InvalidControlChar { block_id: BlockId, code: u32 },
}

impl IrDocument {
    /// Kiểm tra toàn bộ 8 bất biến INV-01..INV-08.
    ///
    /// Trả về `Ok(())` nếu hợp lệ, hoặc `Err(violations)` liệt kê mọi vi phạm tìm thấy.
    pub fn validate_invariants(&self) -> Result<(), Vec<InvariantViolation>> {
        let mut seen_ids: HashSet<&str> = HashSet::new();
        let mut errors: Vec<InvariantViolation> = Vec::new();
        self.validate_blocks(&self.blocks, 0, &mut seen_ids, &mut errors);
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    fn validate_blocks<'a>(
        &'a self,
        blocks: &'a [Block],
        table_depth: usize,
        seen_ids: &mut HashSet<&'a str>,
        errors: &mut Vec<InvariantViolation>,
    ) {
        for block in blocks {
            // INV-01: BlockId duy nhất
            if !seen_ids.insert(block.id()) {
                errors.push(InvariantViolation::DuplicateBlockId(block.id().to_string()));
            }

            match block {
                Block::Paragraph(para) => {
                    // INV-05: kiểm tra ListRef
                    if let Some(list_ref) = &para.list {
                        let valid = self
                            .lists
                            .get(&list_ref.list_id)
                            .is_some_and(|def| (list_ref.level as usize) < def.levels.len());
                        if !valid {
                            errors.push(InvariantViolation::InvalidListRef {
                                block_id: para.id.clone(),
                                list_id: list_ref.list_id.clone(),
                                level: list_ref.level,
                            });
                        }
                    }

                    // INV-04 & INV-08 trên các inline
                    self.validate_inlines(&para.id, &para.inlines, errors);
                }
                Block::Table(table) => {
                    let next_depth = table_depth + 1;
                    if next_depth > 2 {
                        errors.push(InvariantViolation::TableNestingTooDeep {
                            table_id: table.id.clone(),
                            depth: next_depth,
                        });
                    }
                    self.validate_table(table, next_depth, seen_ids, errors);
                }
                Block::Image(img) => {
                    if !self.assets.contains_key(&img.asset_id) {
                        errors.push(InvariantViolation::MissingAsset {
                            block_id: img.id.clone(),
                            asset_id: img.asset_id.clone(),
                        });
                    }
                }
                Block::Equation(eq) => {
                    if !self.equations.contains_key(&eq.eq_id) {
                        errors.push(InvariantViolation::MissingEquation {
                            block_id: eq.id.clone(),
                            eq_id: eq.eq_id.clone(),
                        });
                    }
                }
                Block::PageBreak { .. } | Block::Placeholder(_) => {}
            }
        }
    }

    fn validate_inlines(
        &self,
        block_id: &str,
        inlines: &[Inline],
        errors: &mut Vec<InvariantViolation>,
    ) {
        for inline in inlines {
            match inline {
                Inline::Text { text, .. } => {
                    for ch in text.chars() {
                        if ch.is_control() && ch != '\t' && ch != '\n' {
                            errors.push(InvariantViolation::InvalidControlChar {
                                block_id: block_id.to_string(),
                                code: ch as u32,
                            });
                        }
                    }
                }
                Inline::InlineImage { asset_id, .. } => {
                    if !self.assets.contains_key(asset_id) {
                        errors.push(InvariantViolation::MissingAsset {
                            block_id: block_id.to_string(),
                            asset_id: asset_id.clone(),
                        });
                    }
                }
                Inline::InlineEquation { eq_id } => {
                    if !self.equations.contains_key(eq_id) {
                        errors.push(InvariantViolation::MissingEquation {
                            block_id: block_id.to_string(),
                            eq_id: eq_id.clone(),
                        });
                    }
                }
                Inline::Link { children, .. } => {
                    self.validate_inlines(block_id, children, errors);
                }
                Inline::LineBreak | Inline::Tab | Inline::Symbol { .. } => {}
            }
        }
    }

    fn validate_table<'a>(
        &'a self,
        table: &'a Table,
        current_depth: usize,
        seen_ids: &mut HashSet<&'a str>,
        errors: &mut Vec<InvariantViolation>,
    ) {
        let num_cols = table.grid_cols.len();
        if num_cols == 0 {
            errors.push(InvariantViolation::InvalidTableGrid {
                table_id: table.id.clone(),
            });
        }

        let mut prev_active: Vec<Option<u32>> = vec![None; num_cols];

        for (row_idx, row) in table.rows.iter().enumerate() {
            if !seen_ids.insert(&row.id) {
                errors.push(InvariantViolation::DuplicateBlockId(row.id.clone()));
            }

            let mut curr_active: Vec<Option<u32>> = vec![None; num_cols];
            let mut col_idx: usize = 0;
            let mut span_sum: u32 = 0;
            let mut has_zero_span = false;

            for cell in &row.cells {
                if !seen_ids.insert(&cell.id) {
                    errors.push(InvariantViolation::DuplicateBlockId(cell.id.clone()));
                }

                if cell.grid_span == 0 {
                    has_zero_span = true;
                }
                span_sum = span_sum.saturating_add(cell.grid_span);

                // INV-03: kiểm tra v_merge
                match cell.v_merge {
                    VMerge::None => {}
                    VMerge::Restart => {
                        if col_idx < num_cols && cell.grid_span >= 1 {
                            curr_active[col_idx] = Some(cell.grid_span);
                        }
                    }
                    VMerge::Continue => {
                        let valid = col_idx < num_cols
                            && cell.grid_span >= 1
                            && prev_active[col_idx] == Some(cell.grid_span);
                        if valid {
                            curr_active[col_idx] = Some(cell.grid_span);
                        } else {
                            errors.push(InvariantViolation::InvalidVMerge {
                                table_id: table.id.clone(),
                                row_idx,
                                col_idx,
                            });
                        }
                    }
                }

                col_idx = col_idx.saturating_add(cell.grid_span as usize);

                // INV-06: ô bảng không được rỗng
                if cell.blocks.is_empty() {
                    errors.push(InvariantViolation::EmptyCell {
                        table_id: table.id.clone(),
                        cell_id: cell.id.clone(),
                    });
                } else {
                    self.validate_blocks(&cell.blocks, current_depth, seen_ids, errors);
                }
            }

            if has_zero_span {
                errors.push(InvariantViolation::InvalidTableGrid {
                    table_id: table.id.clone(),
                });
            }

            if num_cols > 0 && span_sum as usize != num_cols {
                errors.push(InvariantViolation::GridSpanMismatch {
                    table_id: table.id.clone(),
                    row_idx,
                    actual: span_sum,
                    expected: num_cols,
                });
            }

            prev_active = curr_active;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::model::{
        Align, Asset, Cell, EquationBlock, EquationData, ImageBlock, ListDef, ListFormat,
        ListLevel, ListRef, Marks, ParaRole, Paragraph, Row, VAlign,
    };

    fn simple_para(id: &str, text: &str) -> Block {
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

    fn simple_cell(id: &str, span: u32, v_merge: VMerge) -> Cell {
        Cell {
            id: id.to_string(),
            grid_span: span,
            v_merge,
            v_align: VAlign::Top,
            shading: None,
            blocks: vec![simple_para(&format!("{id}-p"), "ok")],
        }
    }

    #[test]
    fn empty_document_is_valid() {
        let doc = IrDocument::default();
        assert_eq!(doc.validate_invariants(), Ok(()));
    }

    #[test]
    fn inv01_detects_duplicate_block_row_and_cell_ids() {
        let doc = IrDocument {
            blocks: vec![
                simple_para("B1", "Hello"),
                simple_para("B1", "World"),
                Block::Table(Table {
                    id: "T1".to_string(),
                    grid_cols: vec![500],
                    header_rows: 0,
                    rows: vec![Row {
                        id: "B1".to_string(),
                        cells: vec![simple_cell("T1", 1, VMerge::None)],
                        cant_split: false,
                    }],
                }),
            ],
            ..IrDocument::default()
        };
        let Err(errs) = doc.validate_invariants() else {
            panic!("Expected INV-01 violations");
        };
        assert!(errs.contains(&InvariantViolation::DuplicateBlockId("B1".to_string())));
        assert!(errs.contains(&InvariantViolation::DuplicateBlockId("T1".to_string())));
    }

    #[test]
    fn inv02_detects_empty_grid_cols_zero_span_and_span_mismatch() {
        let doc_empty = IrDocument {
            blocks: vec![Block::Table(Table {
                id: "T-empty".to_string(),
                grid_cols: vec![],
                header_rows: 0,
                rows: vec![],
            })],
            ..IrDocument::default()
        };
        assert_eq!(
            doc_empty.validate_invariants(),
            Err(vec![InvariantViolation::InvalidTableGrid {
                table_id: "T-empty".to_string()
            }])
        );

        let doc_mismatch = IrDocument {
            blocks: vec![Block::Table(Table {
                id: "T-mis".to_string(),
                grid_cols: vec![500, 500, 500],
                header_rows: 0,
                rows: vec![Row {
                    id: "R0".to_string(),
                    cells: vec![
                        simple_cell("C0", 1, VMerge::None),
                        simple_cell("C1", 1, VMerge::None),
                    ],
                    cant_split: false,
                }],
            })],
            ..IrDocument::default()
        };
        assert_eq!(
            doc_mismatch.validate_invariants(),
            Err(vec![InvariantViolation::GridSpanMismatch {
                table_id: "T-mis".to_string(),
                row_idx: 0,
                actual: 2,
                expected: 3,
            }])
        );

        let doc_zero = IrDocument {
            blocks: vec![Block::Table(Table {
                id: "T-zero".to_string(),
                grid_cols: vec![500],
                header_rows: 0,
                rows: vec![Row {
                    id: "R0".to_string(),
                    cells: vec![
                        simple_cell("C0", 0, VMerge::None),
                        simple_cell("C1", 1, VMerge::None),
                    ],
                    cant_split: false,
                }],
            })],
            ..IrDocument::default()
        };
        assert_eq!(
            doc_zero.validate_invariants(),
            Err(vec![InvariantViolation::InvalidTableGrid {
                table_id: "T-zero".to_string(),
            }])
        );
    }

    #[test]
    fn inv03_detects_orphan_or_mismatched_vmerge_continue() {
        let doc_orphan = IrDocument {
            blocks: vec![Block::Table(Table {
                id: "T-v1".to_string(),
                grid_cols: vec![500, 500],
                header_rows: 0,
                rows: vec![Row {
                    id: "R0".to_string(),
                    cells: vec![
                        simple_cell("C0", 1, VMerge::Continue),
                        simple_cell("C1", 1, VMerge::None),
                    ],
                    cant_split: false,
                }],
            })],
            ..IrDocument::default()
        };
        assert_eq!(
            doc_orphan.validate_invariants(),
            Err(vec![InvariantViolation::InvalidVMerge {
                table_id: "T-v1".to_string(),
                row_idx: 0,
                col_idx: 0,
            }])
        );

        // Span khác với ô Restart phía trên (2 vs 1)
        let doc_span_diff = IrDocument {
            blocks: vec![Block::Table(Table {
                id: "T-v2".to_string(),
                grid_cols: vec![500, 500],
                header_rows: 0,
                rows: vec![
                    Row {
                        id: "R0".to_string(),
                        cells: vec![simple_cell("C00", 2, VMerge::Restart)],
                        cant_split: false,
                    },
                    Row {
                        id: "R1".to_string(),
                        cells: vec![
                            simple_cell("C10", 1, VMerge::Continue),
                            simple_cell("C11", 1, VMerge::None),
                        ],
                        cant_split: false,
                    },
                ],
            })],
            ..IrDocument::default()
        };
        assert_eq!(
            doc_span_diff.validate_invariants(),
            Err(vec![InvariantViolation::InvalidVMerge {
                table_id: "T-v2".to_string(),
                row_idx: 1,
                col_idx: 0,
            }])
        );
    }

    #[test]
    fn inv04_detects_missing_assets_and_equations() {
        let doc = IrDocument {
            blocks: vec![
                Block::Image(ImageBlock {
                    id: "IMG-B".to_string(),
                    asset_id: "A1".to_string(),
                    width_emu: 100,
                    height_emu: 100,
                    alt: None,
                }),
                Block::Equation(EquationBlock {
                    id: "EQ-B".to_string(),
                    eq_id: "E1".to_string(),
                    omml: "<m:oMath/>".to_string(),
                    linear_text: "x".to_string(),
                }),
                Block::Paragraph(Paragraph {
                    id: "P1".to_string(),
                    role: ParaRole::Normal,
                    align: Align::Left,
                    list: None,
                    inlines: vec![
                        Inline::Link {
                            url: "https://example.com".to_string(),
                            children: vec![Inline::InlineImage {
                                asset_id: "A2".to_string(),
                                width_emu: 10,
                                height_emu: 10,
                                alt: None,
                            }],
                        },
                        Inline::InlineEquation {
                            eq_id: "E2".to_string(),
                        },
                    ],
                    origin: None,
                }),
            ],
            ..IrDocument::default()
        };
        let Err(errs) = doc.validate_invariants() else {
            panic!("Expected INV-04 violations");
        };
        assert_eq!(errs.len(), 4);

        // Khi thêm đủ assets & equations thì hợp lệ
        let mut valid_doc = doc;
        for id in ["A1", "A2"] {
            valid_doc.assets.insert(
                id.to_string(),
                Asset {
                    id: id.to_string(),
                    mime: "image/png".to_string(),
                    sha256: "00".to_string(),
                    bytes_path: "a.png".to_string(),
                    px_w: 10,
                    px_h: 10,
                },
            );
        }
        for id in ["E1", "E2"] {
            valid_doc.equations.insert(
                id.to_string(),
                EquationData {
                    eq_id: id.to_string(),
                    omml: "<m:oMath/>".to_string(),
                    linear_text: "x".to_string(),
                },
            );
        }
        assert_eq!(valid_doc.validate_invariants(), Ok(()));
    }

    #[test]
    fn inv05_detects_invalid_list_ref() {
        let mut lists = BTreeMap::new();
        lists.insert(
            "L1".to_string(),
            ListDef {
                id: "L1".to_string(),
                levels: vec![ListLevel {
                    format: ListFormat::Decimal,
                    bullet_char: None,
                    start: 1,
                }],
            },
        );
        let doc = IrDocument {
            lists,
            blocks: vec![
                Block::Paragraph(Paragraph {
                    id: "P-ok".to_string(),
                    role: ParaRole::Normal,
                    align: Align::Left,
                    list: Some(ListRef {
                        list_id: "L1".to_string(),
                        level: 0,
                    }),
                    inlines: vec![],
                    origin: None,
                }),
                Block::Paragraph(Paragraph {
                    id: "P-bad-lvl".to_string(),
                    role: ParaRole::Normal,
                    align: Align::Left,
                    list: Some(ListRef {
                        list_id: "L1".to_string(),
                        level: 1,
                    }),
                    inlines: vec![],
                    origin: None,
                }),
                Block::Paragraph(Paragraph {
                    id: "P-bad-id".to_string(),
                    role: ParaRole::Normal,
                    align: Align::Left,
                    list: Some(ListRef {
                        list_id: "L-missing".to_string(),
                        level: 0,
                    }),
                    inlines: vec![],
                    origin: None,
                }),
            ],
            ..IrDocument::default()
        };
        let Err(errs) = doc.validate_invariants() else {
            panic!("Expected INV-05 violations");
        };
        assert_eq!(errs.len(), 2);
    }

    #[test]
    fn inv06_detects_empty_cell() {
        let doc = IrDocument {
            blocks: vec![Block::Table(Table {
                id: "T1".to_string(),
                grid_cols: vec![500],
                header_rows: 0,
                rows: vec![Row {
                    id: "R0".to_string(),
                    cells: vec![Cell {
                        id: "C0".to_string(),
                        grid_span: 1,
                        v_merge: VMerge::None,
                        v_align: VAlign::Top,
                        shading: None,
                        blocks: vec![],
                    }],
                    cant_split: false,
                }],
            })],
            ..IrDocument::default()
        };
        assert_eq!(
            doc.validate_invariants(),
            Err(vec![InvariantViolation::EmptyCell {
                table_id: "T1".to_string(),
                cell_id: "C0".to_string(),
            }])
        );
    }

    #[test]
    fn inv07_allows_depth_2_and_rejects_depth_3() {
        let level3 = Table {
            id: "T3".to_string(),
            grid_cols: vec![100],
            header_rows: 0,
            rows: vec![Row {
                id: "R3".to_string(),
                cells: vec![simple_cell("C3", 1, VMerge::None)],
                cant_split: false,
            }],
        };
        let level2 = Table {
            id: "T2".to_string(),
            grid_cols: vec![100],
            header_rows: 0,
            rows: vec![Row {
                id: "R2".to_string(),
                cells: vec![Cell {
                    id: "C2".to_string(),
                    grid_span: 1,
                    v_merge: VMerge::None,
                    v_align: VAlign::Top,
                    shading: None,
                    blocks: vec![Block::Table(level3)],
                }],
                cant_split: false,
            }],
        };
        let level1 = Table {
            id: "T1".to_string(),
            grid_cols: vec![100],
            header_rows: 0,
            rows: vec![Row {
                id: "R1".to_string(),
                cells: vec![Cell {
                    id: "C1".to_string(),
                    grid_span: 1,
                    v_merge: VMerge::None,
                    v_align: VAlign::Top,
                    shading: None,
                    blocks: vec![Block::Table(level2.clone())],
                }],
                cant_split: false,
            }],
        };

        // Depth 2 (T2 -> T3) hợp lệ
        let doc_depth2 = IrDocument {
            blocks: vec![Block::Table(level2)],
            ..IrDocument::default()
        };
        assert_eq!(doc_depth2.validate_invariants(), Ok(()));

        // Depth 3 (T1 -> T2 -> T3) vi phạm INV-07
        let doc_depth3 = IrDocument {
            blocks: vec![Block::Table(level1)],
            ..IrDocument::default()
        };
        assert_eq!(
            doc_depth3.validate_invariants(),
            Err(vec![InvariantViolation::TableNestingTooDeep {
                table_id: "T3".to_string(),
                depth: 3,
            }])
        );
    }

    #[test]
    fn inv08_detects_control_chars_including_inside_links() {
        let doc_ok = IrDocument {
            blocks: vec![simple_para("P-ok", "Hello\tWorld\nLine2")],
            ..IrDocument::default()
        };
        assert_eq!(doc_ok.validate_invariants(), Ok(()));

        let doc_bad = IrDocument {
            blocks: vec![Block::Paragraph(Paragraph {
                id: "P-bad".to_string(),
                role: ParaRole::Normal,
                align: Align::Left,
                list: None,
                inlines: vec![Inline::Link {
                    url: "https://example.com".to_string(),
                    children: vec![Inline::Text {
                        text: "bad\u{0007}bell".to_string(),
                        marks: Marks::default(),
                    }],
                }],
                origin: None,
            })],
            ..IrDocument::default()
        };
        assert_eq!(
            doc_bad.validate_invariants(),
            Err(vec![InvariantViolation::InvalidControlChar {
                block_id: "P-bad".to_string(),
                code: 0x0007,
            }])
        );
    }
}
