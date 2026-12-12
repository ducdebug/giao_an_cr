use std::collections::BTreeMap;

use ir::{Block, Inline, ListDef, ListFormat, ListId, ListLevel, ListRef, inlines_plain_text};

/// Bộ sửa nhanh cục bộ không cần mạng (FR-4-A-06, Bước R2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalFixKind {
    FragmentedLines,
    MessySpacing,
    BrokenList,
}

/// Chạy sửa nhanh cục bộ trên danh sách khối trong vùng chọn; trả về `true` nếu có thay đổi.
pub fn apply_local_fix(
    blocks: &mut Vec<Block>,
    lists: &mut BTreeMap<ListId, ListDef>,
    kind: LocalFixKind,
) -> bool {
    match kind {
        LocalFixKind::FragmentedLines => fix_fragmented_lines(blocks),
        LocalFixKind::MessySpacing => fix_messy_spacing(blocks),
        LocalFixKind::BrokenList => fix_broken_list(blocks, lists),
    }
}

/// Nối các `Inline::LineBreak` vỡ giữa câu và nối 2 đoạn ngắn vỡ giữa câu.
pub fn fix_fragmented_lines(blocks: &mut Vec<Block>) -> bool {
    let mut changed = false;

    for block in blocks.iter_mut() {
        match block {
            Block::Paragraph(p) => {
                if merge_inlines_line_breaks(&mut p.inlines) {
                    changed = true;
                }
            }
            Block::Table(t) => {
                for row in &mut t.rows {
                    for cell in &mut row.cells {
                        if fix_fragmented_lines(&mut cell.blocks) {
                            changed = true;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // Nối 2 đoạn Normal liên tiếp nếu đoạn trước không kết thúc bằng dấu kết câu và đoạn sau bắt đầu bằng chữ thường
    let mut merged: Vec<Block> = Vec::with_capacity(blocks.len());
    for block in blocks.drain(..) {
        let should_merge = if let (Some(Block::Paragraph(prev)), Block::Paragraph(curr)) =
            (merged.last(), &block)
        {
            prev.role == curr.role
                && prev.list.is_none()
                && curr.list.is_none()
                && should_join_paragraph_texts(
                    &inlines_plain_text(&prev.inlines),
                    &inlines_plain_text(&curr.inlines),
                )
        } else {
            false
        };

        if should_merge {
            if let (Some(Block::Paragraph(prev)), Block::Paragraph(curr)) =
                (merged.last_mut(), block)
            {
                let prev_text = inlines_plain_text(&prev.inlines);
                if !prev_text.ends_with(char::is_whitespace) {
                    prev.inlines.push(Inline::Text {
                        text: " ".to_string(),
                        marks: ir::Marks::default(),
                    });
                }
                prev.inlines.extend(curr.inlines);
                changed = true;
            }
        } else {
            merged.push(block);
        }
    }
    *blocks = merged;
    changed
}

fn merge_inlines_line_breaks(inlines: &mut Vec<Inline>) -> bool {
    let mut changed = false;
    let mut out: Vec<Inline> = Vec::with_capacity(inlines.len());
    let mut i = 0;

    while i < inlines.len() {
        if matches!(inlines[i], Inline::LineBreak) {
            let prev_char = out.last().and_then(last_non_ws_char);
            let next_char = inlines.get(i + 1).and_then(first_non_ws_char);

            let is_mid_sentence = prev_char.is_some_and(|c| !matches!(c, '.' | '?' | '!' | ':'))
                && next_char.is_some_and(|c| c.is_lowercase() || c.is_alphabetic());

            if is_mid_sentence {
                out.push(Inline::Text {
                    text: " ".to_string(),
                    marks: ir::Marks::default(),
                });
                changed = true;
                i += 1;
                continue;
            }
        }
        out.push(inlines[i].clone());
        i += 1;
    }

    if changed {
        *inlines = out;
    }
    changed
}

fn should_join_paragraph_texts(prev: &str, curr: &str) -> bool {
    let p_trim = prev.trim_end();
    let c_trim = curr.trim_start();
    if p_trim.is_empty() || c_trim.is_empty() {
        return false;
    }
    let last_ch = p_trim.chars().last();
    let first_ch = c_trim.chars().next();
    last_ch.is_some_and(|c| !matches!(c, '.' | '?' | '!' | ':' | ';'))
        && first_ch.is_some_and(|c| c.is_lowercase())
}

fn last_non_ws_char(inline: &Inline) -> Option<char> {
    match inline {
        Inline::Text { text, .. } => text.trim_end().chars().last(),
        Inline::Link { children, .. } => children.iter().rev().find_map(last_non_ws_char),
        _ => None,
    }
}

fn first_non_ws_char(inline: &Inline) -> Option<char> {
    match inline {
        Inline::Text { text, .. } => text.trim_start().chars().next(),
        Inline::Link { children, .. } => children.iter().find_map(first_non_ws_char),
        _ => None,
    }
}

/// Dọn đoạn rỗng liên tiếp, tab/khoảng trắng thừa đầu dòng và nhiều dấu cách kề nhau.
pub fn fix_messy_spacing(blocks: &mut Vec<Block>) -> bool {
    let mut changed = false;

    for block in blocks.iter_mut() {
        match block {
            Block::Paragraph(p) => {
                // Bỏ Tab thừa ở đầu đoạn
                while matches!(p.inlines.first(), Some(Inline::Tab)) {
                    p.inlines.remove(0);
                    changed = true;
                }
                for (idx, inline) in p.inlines.iter_mut().enumerate() {
                    if let Inline::Text { text, .. } = inline {
                        let collapsed = collapse_spaces(text, idx == 0);
                        if collapsed != *text {
                            *text = collapsed;
                            changed = true;
                        }
                    }
                }
            }
            Block::Table(t) => {
                for row in &mut t.rows {
                    for cell in &mut row.cells {
                        if fix_messy_spacing(&mut cell.blocks) {
                            changed = true;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // Xóa các đoạn rỗng liên tiếp (giữ lại ít nhất 1 khối để không vi phạm INV-06 khi ở trong ô bảng)
    let orig_len = blocks.len();
    let mut cleaned: Vec<Block> = Vec::with_capacity(orig_len);
    for block in blocks.drain(..) {
        let is_empty_para = matches!(
            &block,
            Block::Paragraph(p) if inlines_plain_text(&p.inlines).trim().is_empty()
                && !p.inlines.iter().any(|i| matches!(i, Inline::InlineImage { .. } | Inline::InlineEquation { .. }))
        );
        if is_empty_para && !cleaned.is_empty() {
            // Bỏ đoạn rỗng thừa
            changed = true;
            continue;
        }
        cleaned.push(block);
    }

    // Nếu đầu danh sách là đoạn rỗng và sau nó còn khối khác -> bỏ luôn đoạn rỗng đầu
    while cleaned.len() > 1 {
        let first_empty = matches!(
            cleaned.first(),
            Some(Block::Paragraph(p)) if inlines_plain_text(&p.inlines).trim().is_empty()
                && !p.inlines.iter().any(|i| matches!(i, Inline::InlineImage { .. } | Inline::InlineEquation { .. }))
        );
        if first_empty {
            cleaned.remove(0);
            changed = true;
        } else {
            break;
        }
    }

    *blocks = cleaned;
    changed
}

fn collapse_spaces(s: &str, trim_leading: bool) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = false;
    let src = if trim_leading { s.trim_start() } else { s };
    for ch in src.chars() {
        if ch == ' ' || ch == '\t' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out
}

/// Nhận diện đoạn gõ tay `1.`, `2.`, `a)`, `- `, `• ` thành `ListRef` chuẩn.
pub fn fix_broken_list(blocks: &mut [Block], lists: &mut BTreeMap<ListId, ListDef>) -> bool {
    let mut changed = false;
    let mut active_list_id: Option<(ListFormat, ListId)> = None;

    for block in blocks.iter_mut() {
        match block {
            Block::Paragraph(p) => {
                if p.list.is_some() {
                    continue;
                }
                let text = inlines_plain_text(&p.inlines);
                if let Some((fmt, strip_len)) = detect_manual_list_prefix(&text) {
                    let list_id = match &active_list_id {
                        Some((prev_fmt, id)) if *prev_fmt == fmt => id.clone(),
                        _ => {
                            let new_id = format!("L-FIX-{}", lists.len() + 1);
                            lists.insert(
                                new_id.clone(),
                                ListDef {
                                    id: new_id.clone(),
                                    levels: vec![ListLevel {
                                        format: fmt,
                                        bullet_char: if fmt == ListFormat::Bullet {
                                            Some('•')
                                        } else {
                                            None
                                        },
                                        start: 1,
                                    }],
                                },
                            );
                            active_list_id = Some((fmt, new_id.clone()));
                            new_id
                        }
                    };
                    strip_leading_chars(&mut p.inlines, strip_len);
                    p.list = Some(ListRef { list_id, level: 0 });
                    changed = true;
                } else {
                    active_list_id = None;
                }
            }
            Block::Table(t) => {
                active_list_id = None;
                for row in &mut t.rows {
                    for cell in &mut row.cells {
                        if fix_broken_list(&mut cell.blocks, lists) {
                            changed = true;
                        }
                    }
                }
            }
            _ => {
                active_list_id = None;
            }
        }
    }

    changed
}

/// Phát hiện tiền tố danh sách gõ tay ở đầu chuỗi; trả về `(ListFormat, số ký tự char cần cắt)`.
fn detect_manual_list_prefix(raw: &str) -> Option<(ListFormat, usize)> {
    let leading_ws = raw.chars().take_while(|c| c.is_whitespace()).count();
    let trimmed = &raw[raw
        .char_indices()
        .nth(leading_ws)
        .map_or(raw.len(), |(i, _)| i)..];

    // Bullet: "- ", "• ", "– ", "* ", "+ "
    for bullet in ["- ", "• ", "– ", "* ", "+ "] {
        if trimmed.starts_with(bullet) {
            return Some((ListFormat::Bullet, leading_ws + bullet.chars().count()));
        }
    }

    let chars: Vec<char> = trimmed.chars().collect();
    // Decimal: "1. " hoặc "1) "
    let mut digits = 0;
    while digits < chars.len() && chars[digits].is_ascii_digit() {
        digits += 1;
    }
    if digits > 0
        && digits <= 3
        && digits + 1 < chars.len()
        && matches!(chars[digits], '.' | ')')
        && chars[digits + 1] == ' '
    {
        return Some((ListFormat::Decimal, leading_ws + digits + 2));
    }

    // LowerLetter / UpperLetter: "a) ", "a. ", "A. "
    if chars.len() >= 3
        && chars[0].is_ascii_alphabetic()
        && matches!(chars[1], '.' | ')')
        && chars[2] == ' '
    {
        let fmt = if chars[0].is_ascii_lowercase() {
            ListFormat::LowerLetter
        } else {
            ListFormat::UpperLetter
        };
        return Some((fmt, leading_ws + 3));
    }

    None
}

fn strip_leading_chars(inlines: &mut Vec<Inline>, mut remaining: usize) {
    for inline in inlines.iter_mut() {
        if remaining == 0 {
            break;
        }
        if let Inline::Text { text, .. } = inline {
            let char_count = text.chars().count();
            if char_count <= remaining {
                text.clear();
                remaining -= char_count;
            } else {
                let byte_pos = text
                    .char_indices()
                    .nth(remaining)
                    .map_or(text.len(), |(i, _)| i);
                text.drain(..byte_pos);
                remaining = 0;
            }
        }
    }
    inlines.retain(|i| !matches!(i, Inline::Text { text, .. } if text.is_empty()));
}
