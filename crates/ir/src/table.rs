use std::ops::RangeInclusive;

use crate::model::{Table, VMerge};

/// Tính các cụm hàng nguyên tử (atomic row groups) của bảng theo SRS Mục 4.4.
///
/// Các hàng liên tiếp có ô `v_merge == VMerge::Continue` sẽ được gom thành một cụm
/// không thể tách rời, bảo đảm khi cắt bảng theo cụm luôn giữ nguyên bất biến INV-03.
pub fn compute_atomic_row_groups(table: &Table) -> Vec<RangeInclusive<usize>> {
    let mut groups = Vec::new();
    let n = table.rows.len();
    if n == 0 {
        return groups;
    }
    let mut start = 0;
    for i in 0..n {
        let next_has_continue = table
            .rows
            .get(i + 1)
            .is_some_and(|r| r.cells.iter().any(|c| c.v_merge == VMerge::Continue));
        if i == n - 1 || !next_has_continue {
            groups.push(start..=i);
            start = i + 1;
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::model::{Align, Block, Cell, IrDocument, ParaRole, Paragraph, Row, VAlign, VMerge};

    fn make_cell(id: &str, grid_span: u32, v_merge: VMerge) -> Cell {
        Cell {
            id: id.to_string(),
            grid_span,
            v_merge,
            v_align: VAlign::Top,
            shading: None,
            blocks: vec![Block::Paragraph(Paragraph {
                id: format!("{id}-p"),
                role: ParaRole::Normal,
                align: Align::Left,
                list: None,
                inlines: vec![],
                origin: None,
            })],
        }
    }

    #[test]
    fn empty_table_has_no_atomic_groups() {
        let table = Table {
            id: "T0".to_string(),
            grid_cols: vec![500, 500],
            header_rows: 0,
            rows: vec![],
        };
        assert!(compute_atomic_row_groups(&table).is_empty());
    }

    #[test]
    fn atomic_groups_keep_vmerge_rows_together() {
        let table = Table {
            id: "T1".to_string(),
            grid_cols: vec![500, 500],
            header_rows: 0,
            rows: vec![
                Row {
                    id: "R0".to_string(),
                    cells: vec![
                        make_cell("C00", 1, VMerge::Restart),
                        make_cell("C01", 1, VMerge::None),
                    ],
                    cant_split: false,
                },
                Row {
                    id: "R1".to_string(),
                    cells: vec![
                        make_cell("C10", 1, VMerge::Continue),
                        make_cell("C11", 1, VMerge::None),
                    ],
                    cant_split: false,
                },
                Row {
                    id: "R2".to_string(),
                    cells: vec![
                        make_cell("C20", 1, VMerge::None),
                        make_cell("C21", 1, VMerge::None),
                    ],
                    cant_split: false,
                },
            ],
        };

        let groups = compute_atomic_row_groups(&table);
        assert_eq!(groups, vec![0..=1, 2..=2]);

        let doc = IrDocument {
            blocks: vec![Block::Table(table)],
            ..IrDocument::default()
        };
        assert_eq!(doc.validate_invariants(), Ok(()));
    }

    #[test]
    fn atomic_groups_merge_overlapping_staggered_vmerges() {
        // Cột 0 gộp hàng 0..=1, cột 1 gộp hàng 1..=2 => cả 3 hàng 0..=2 là 1 cụm nguyên tử
        let table = Table {
            id: "T2".to_string(),
            grid_cols: vec![500, 500],
            header_rows: 0,
            rows: vec![
                Row {
                    id: "R0".to_string(),
                    cells: vec![
                        make_cell("C00", 1, VMerge::Restart),
                        make_cell("C01", 1, VMerge::None),
                    ],
                    cant_split: false,
                },
                Row {
                    id: "R1".to_string(),
                    cells: vec![
                        make_cell("C10", 1, VMerge::Continue),
                        make_cell("C11", 1, VMerge::Restart),
                    ],
                    cant_split: false,
                },
                Row {
                    id: "R2".to_string(),
                    cells: vec![
                        make_cell("C20", 1, VMerge::None),
                        make_cell("C21", 1, VMerge::Continue),
                    ],
                    cant_split: false,
                },
            ],
        };

        let groups = compute_atomic_row_groups(&table);
        assert_eq!(groups, vec![0..=2]);
    }

    /// Sinh bảng hợp lệ ngẫu nhiên có `grid_span` và `v_merge`.
    fn arb_valid_table() -> impl Strategy<Value = Table> {
        (1usize..=6, 1usize..=10).prop_flat_map(|(num_cols, num_rows)| {
            // Với mỗi hàng, sinh vector hành động ngẫu nhiên (span + vmerge choice)
            prop::collection::vec(
                prop::collection::vec((1u32..=6, 0u8..=2), num_cols),
                num_rows,
            )
            .prop_map(move |row_seeds| {
                let mut prev_active: Vec<Option<u32>> = vec![None; num_cols];
                let mut rows = Vec::with_capacity(num_rows);

                for (r_idx, seeds) in row_seeds.into_iter().enumerate() {
                    let mut curr_active: Vec<Option<u32>> = vec![None; num_cols];
                    let mut cells = Vec::new();
                    let mut col = 0usize;
                    let mut c_idx = 0usize;

                    while col < num_cols {
                        let (raw_span, mode) = seeds[col];
                        let remaining = (num_cols - col) as u32;

                        // Nếu cột này có thể Continue từ hàng trên và mode == 2
                        let (span, v_merge) = if mode == 2 {
                            if let Some(prev_span) = prev_active[col] {
                                if prev_span <= remaining {
                                    (prev_span, VMerge::Continue)
                                } else {
                                    let s = ((raw_span - 1) % remaining) + 1;
                                    (s, VMerge::None)
                                }
                            } else {
                                let s = ((raw_span - 1) % remaining) + 1;
                                (s, VMerge::Restart)
                            }
                        } else {
                            let s = ((raw_span - 1) % remaining) + 1;
                            let vm = if mode == 1 {
                                VMerge::Restart
                            } else {
                                VMerge::None
                            };
                            (s, vm)
                        };

                        if matches!(v_merge, VMerge::Restart | VMerge::Continue) {
                            curr_active[col] = Some(span);
                        }

                        cells.push(make_cell(&format!("R{r_idx}-C{c_idx}"), span, v_merge));
                        col += span as usize;
                        c_idx += 1;
                    }

                    prev_active = curr_active;
                    rows.push(Row {
                        id: format!("R{r_idx}"),
                        cells,
                        cant_split: false,
                    });
                }

                Table {
                    id: "T-PROP".to_string(),
                    grid_cols: vec![1000; num_cols],
                    header_rows: 0,
                    rows,
                }
            })
        })
    }

    proptest! {
        #[test]
        fn every_atomic_group_slice_is_a_valid_subtable(table in arb_valid_table()) {
            // Bảng gốc phải hợp lệ
            let orig_doc = IrDocument {
                blocks: vec![Block::Table(table.clone())],
                ..IrDocument::default()
            };
            prop_assert_eq!(orig_doc.validate_invariants(), Ok(()));

            let groups = compute_atomic_row_groups(&table);

            // Các cụm phải phủ kín 0..table.rows.len() và không chồng lấn
            let mut covered = 0usize;
            for (g_idx, range) in groups.iter().enumerate() {
                prop_assert_eq!(*range.start(), covered);
                covered = *range.end() + 1;

                let sub_table = Table {
                    id: format!("T-SUB-{g_idx}"),
                    grid_cols: table.grid_cols.clone(),
                    header_rows: 0,
                    rows: table.rows[range.clone()].to_vec(),
                };
                let sub_doc = IrDocument {
                    blocks: vec![Block::Table(sub_table)],
                    ..IrDocument::default()
                };
                prop_assert_eq!(sub_doc.validate_invariants(), Ok(()));
            }
            prop_assert_eq!(covered, table.rows.len());
        }
    }
}
