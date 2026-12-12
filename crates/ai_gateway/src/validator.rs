use std::collections::{HashMap, HashSet};

use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

use crate::placeholder::PreparedSlice;
use crate::schema::{
    AI_RESPONSE_SCHEMA_JSON, AI_SCHEMA_VERSION, AiBlock, AiFixResponse, AiInline, AiResponseStatus,
    AiTable, IssueType,
};

/// Lỗi kiểm duyệt phản hồi AI theo SRS Mục 5.6 (V-01..V-14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationViolation {
    pub rule: &'static str,
    pub detail: String,
}

impl std::fmt::Display for ValidationViolation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Vi phạm {}: {}", self.rule, self.detail)
    }
}

/// Kiểm duyệt thuần hàm (V-01..V-12, V-14) phản hồi JSON thô từ AI trước khi áp dụng vào tài liệu.
/// (V-13 được kiểm tra ngay sau khi ghép thử vào tài liệu tại `ai_gateway::lib`).
pub fn validate_ai_response(
    raw_response: &str,
    slice: &PreparedSlice,
) -> Result<AiFixResponse, Vec<ValidationViolation>> {
    let mut violations = Vec::new();

    // V-01: Độ dài <= 3x kích thước request (tối thiểu 4096 byte để không chặn request nhỏ)
    let max_len = slice.request_json.len().saturating_mul(3).max(4096);
    if raw_response.len() > max_len {
        return Err(vec![ValidationViolation {
            rule: "V-01",
            detail: format!(
                "Phản hồi quá dài ({} > {max_len} bytes)",
                raw_response.len()
            ),
        }]);
    }

    // Lột khung markdown nếu model vô tình bọc ```json ... ``` trước khi parse?
    // Theo V-01/V-11 ta giữ strict JSON: chỉ trim whitespace!
    let json_val: Value = match serde_json::from_str(raw_response.trim()) {
        Ok(v) => v,
        Err(e) => {
            return Err(vec![ValidationViolation {
                rule: "V-01",
                detail: format!("JSON không hợp lệ: {e}"),
            }]);
        }
    };

    // V-02: schema_version khớp
    if json_val.get("schema_version").and_then(Value::as_str) != Some(AI_SCHEMA_VERSION) {
        violations.push(ValidationViolation {
            rule: "V-02",
            detail: "schema_version không khớp '1.0'".to_string(),
        });
    }

    // V-03: Kiểm tra JSON Schema draft 2020-12 (SRS Phụ lục 12.2)
    if let Ok(schema_val) = serde_json::from_str::<Value>(AI_RESPONSE_SCHEMA_JSON)
        && let Ok(validator) = jsonschema::validator_for(&schema_val)
    {
        for err in validator.iter_errors(&json_val) {
            violations.push(ValidationViolation {
                rule: "V-03",
                detail: format!("Sai schema tại '{}': {err}", err.instance_path),
            });
            if violations.len() >= 6 {
                break;
            }
        }
    }

    if !violations.is_empty() {
        return Err(violations);
    }

    let mut parsed: AiFixResponse = match serde_json::from_value(json_val) {
        Ok(r) => r,
        Err(e) => {
            return Err(vec![ValidationViolation {
                rule: "V-03",
                detail: format!("Không giải mã được cấu trúc AiFixResponse: {e}"),
            }]);
        }
    };

    // V-14: chuẩn hóa summary_vi (<= 200 ký tự, có câu mặc định nếu trống)
    if parsed.summary_vi.trim().is_empty() {
        parsed.summary_vi = "AI đã chỉnh lại bố cục vùng được chọn.".to_string();
    } else if parsed.summary_vi.chars().count() > 200 {
        parsed.summary_vi = parsed.summary_vi.chars().take(200).collect();
    }

    // Nếu AI báo no_change_needed hoặc cannot_fix thì không cần sửa tài liệu -> đạt kiểm duyệt ngay
    if matches!(
        parsed.status,
        AiResponseStatus::NoChangeNeeded | AiResponseStatus::CannotFix
    ) {
        return Ok(parsed);
    }

    // V-10: số khối <= 3x ban đầu (tối thiểu 3)
    let max_blocks = slice.request.region.blocks.len().saturating_mul(3).max(3);
    if parsed.blocks.len() > max_blocks {
        violations.push(ValidationViolation {
            rule: "V-10",
            detail: format!(
                "Số khối đầu ra ({}) vượt quá 3x đầu vào ({})",
                parsed.blocks.len(),
                slice.request.region.blocks.len()
            ),
        });
    }

    // Thu thập refs, URLs, IDs, marks, bảng, văn bản từ response
    let mut resp_refs: HashMap<String, usize> = HashMap::new();
    let mut resp_ids: HashSet<String> = HashSet::new();
    let mut resp_text = String::new();

    let allowed_marks: HashSet<&str> = slice
        .request
        .constraints
        .allowed_marks
        .iter()
        .map(String::as_str)
        .collect();

    inspect_ai_blocks(
        &parsed.blocks,
        0,
        &slice.placeholders.sent_ids,
        &slice.placeholders.sent_urls,
        &allowed_marks,
        &mut resp_refs,
        &mut resp_ids,
        &mut resp_text,
        &mut violations,
    );

    // V-05: Bảo toàn 100% tập placeholder IMG_* và EQ_*, mỗi ref xuất hiện đúng 1 lần
    let expected_refs: HashSet<&str> = slice
        .placeholders
        .must_keep_refs
        .iter()
        .map(String::as_str)
        .collect();
    for &req_ref in &expected_refs {
        let count = resp_refs.get(req_ref).copied().unwrap_or(0);
        if count != 1 {
            violations.push(ValidationViolation {
                rule: "V-05",
                detail: format!("Placeholder '{req_ref}' xuất hiện {count} lần (yêu cầu đúng 1)"),
            });
        }
    }
    for (r, &count) in &resp_refs {
        if !expected_refs.contains(r.as_str()) {
            violations.push(ValidationViolation {
                rule: "V-05",
                detail: format!("Xuất hiện placeholder lạ '{r}' ({count} lần)"),
            });
        }
    }

    // V-07 & V-10 (ký tự): Bảo toàn văn bản
    let req_text = extract_ai_blocks_text(&slice.request.region.blocks);
    let is_garbled = slice.request.issue_types.contains(&IssueType::GarbledFont);
    let is_broken_list = slice.request.issue_types.contains(&IssueType::BrokenList);

    if is_garbled {
        // Cho phép chuyển mã ký tự nhưng tổng độ dài phải nằm trong ±30%
        let req_len = req_text.chars().filter(|c| !c.is_whitespace()).count();
        let resp_len = resp_text.chars().filter(|c| !c.is_whitespace()).count();
        if req_len > 0 {
            let min_len = (req_len * 70) / 100;
            let max_len = (req_len * 130) / 100 + 3;
            if resp_len < min_len || resp_len > max_len {
                violations.push(ValidationViolation {
                    rule: "V-07",
                    detail: format!(
                        "Độ dài chữ sau chuyển mã ({resp_len}) lệch quá ±30% so với bản gốc ({req_len})"
                    ),
                });
            }
        }
    } else {
        // Kiểm tra V-10 độ dài <= 1.2x
        let req_chars = req_text.chars().filter(|c| !c.is_whitespace()).count();
        let resp_chars = resp_text.chars().filter(|c| !c.is_whitespace()).count();
        let max_chars = ((req_chars * 120) / 100).max(req_chars + 15);
        if resp_chars > max_chars {
            violations.push(ValidationViolation {
                rule: "V-10",
                detail: format!("Tổng ký tự đầu ra ({resp_chars}) vượt 1.2x đầu vào ({req_chars})"),
            });
        }

        // V-07: So sánh đa tập từ (Unicode NFC, lowercase)
        let (diff_words, total_words) = word_multiset_diff(&req_text, &resp_text, is_broken_list);
        let allowed_diff = ((total_words * 2) / 100).max(3);
        if diff_words > allowed_diff {
            violations.push(ValidationViolation {
                rule: "V-07",
                detail: format!(
                    "Nội dung văn bản bị thay đổi quá ngưỡng (sai khác {diff_words} từ > cho phép {allowed_diff})"
                ),
            });
        }
    }

    if violations.is_empty() {
        Ok(parsed)
    } else {
        Err(violations)
    }
}

#[allow(clippy::too_many_arguments)]
fn inspect_ai_blocks(
    blocks: &[AiBlock],
    table_depth: usize,
    sent_ids: &HashSet<String>,
    sent_urls: &HashSet<String>,
    allowed_marks: &HashSet<&str>,
    resp_refs: &mut HashMap<String, usize>,
    resp_ids: &mut HashSet<String>,
    resp_text: &mut String,
    violations: &mut Vec<ValidationViolation>,
) {
    for block in blocks {
        match block {
            AiBlock::Paragraph(p) => {
                check_id(&p.id, sent_ids, resp_ids, violations);
                inspect_ai_inlines(
                    &p.inlines,
                    sent_urls,
                    allowed_marks,
                    resp_refs,
                    resp_text,
                    violations,
                );
                resp_text.push('\n');
            }
            AiBlock::Table(t) => {
                check_id(&t.id, sent_ids, resp_ids, violations);
                let next_depth = table_depth + 1;
                if next_depth > 2 {
                    violations.push(ValidationViolation {
                        rule: "V-08",
                        detail: format!("Bảng lồng quá 2 cấp (depth={next_depth})"),
                    });
                }
                validate_ai_table_structure(t, violations);
                for row in &t.rows {
                    check_id(&row.id, sent_ids, resp_ids, violations);
                    for cell in &row.cells {
                        check_id(&cell.id, sent_ids, resp_ids, violations);
                        if cell.blocks.is_empty() {
                            violations.push(ValidationViolation {
                                rule: "V-08",
                                detail: "Ô bảng rỗng (vi phạm INV-06)".to_string(),
                            });
                        }
                        inspect_ai_blocks(
                            &cell.blocks,
                            next_depth,
                            sent_ids,
                            sent_urls,
                            allowed_marks,
                            resp_refs,
                            resp_ids,
                            resp_text,
                            violations,
                        );
                    }
                }
            }
            AiBlock::ImageRef { id, ref_id } | AiBlock::EquationRef { id, ref_id } => {
                check_id(id, sent_ids, resp_ids, violations);
                *resp_refs.entry(ref_id.clone()).or_insert(0) += 1;
            }
            AiBlock::PageBreak { id } => {
                check_id(id, sent_ids, resp_ids, violations);
            }
        }
    }
}

fn inspect_ai_inlines(
    inlines: &[AiInline],
    sent_urls: &HashSet<String>,
    allowed_marks: &HashSet<&str>,
    resp_refs: &mut HashMap<String, usize>,
    resp_text: &mut String,
    violations: &mut Vec<ValidationViolation>,
) {
    for inline in inlines {
        match inline {
            AiInline::Text { text, marks } => {
                // V-04: marks nằm trong constraints
                for m in marks {
                    if !allowed_marks.contains(m.as_str()) {
                        violations.push(ValidationViolation {
                            rule: "V-04",
                            detail: format!("Mark '{m}' không nằm trong danh sách cho phép"),
                        });
                    }
                }
                // V-11: cấm thẻ rác XML/HTML/Markdown & ký tự điều khiển
                check_text_cleanliness(text, violations);
                resp_text.push_str(text);
            }
            AiInline::LineBreak => resp_text.push(' '),
            AiInline::Tab => resp_text.push(' '),
            AiInline::ImageRef { ref_id } | AiInline::EquationRef { ref_id, .. } => {
                *resp_refs.entry(ref_id.clone()).or_insert(0) += 1;
            }
            AiInline::Link { url, children } => {
                // V-06: không được sinh URL mới
                if !sent_urls.contains(url) {
                    violations.push(ValidationViolation {
                        rule: "V-06",
                        detail: format!("URL liên kết '{url}' không có trong vùng gửi đi"),
                    });
                }
                inspect_ai_inlines(
                    children,
                    sent_urls,
                    allowed_marks,
                    resp_refs,
                    resp_text,
                    violations,
                );
            }
        }
    }
}

fn check_id(
    id: &Option<String>,
    sent_ids: &HashSet<String>,
    resp_ids: &mut HashSet<String>,
    violations: &mut Vec<ValidationViolation>,
) {
    if let Some(id_str) = id {
        if !sent_ids.contains(id_str) {
            violations.push(ValidationViolation {
                rule: "V-09",
                detail: format!("id '{id_str}' không thuộc vùng gửi đi"),
            });
        } else if !resp_ids.insert(id_str.clone()) {
            violations.push(ValidationViolation {
                rule: "V-09",
                detail: format!("id '{id_str}' bị trùng lặp trong phản hồi"),
            });
        }
    }
}

fn validate_ai_table_structure(table: &AiTable, violations: &mut Vec<ValidationViolation>) {
    let num_cols = table.grid_cols.len();
    if num_cols == 0 {
        violations.push(ValidationViolation {
            rule: "V-08",
            detail: "Bảng có grid_cols rỗng".to_string(),
        });
        return;
    }

    let mut prev_active: Vec<Option<u32>> = vec![None; num_cols];
    for (row_idx, row) in table.rows.iter().enumerate() {
        let mut curr_active: Vec<Option<u32>> = vec![None; num_cols];
        let mut col_idx = 0usize;
        let mut span_sum = 0u32;

        for cell in &row.cells {
            if cell.grid_span == 0 {
                violations.push(ValidationViolation {
                    rule: "V-08",
                    detail: format!("Hàng {row_idx} có ô grid_span = 0"),
                });
            }
            span_sum = span_sum.saturating_add(cell.grid_span);

            match cell.v_merge.as_str() {
                "restart" => {
                    if col_idx < num_cols && cell.grid_span >= 1 {
                        curr_active[col_idx] = Some(cell.grid_span);
                    }
                }
                "continue" => {
                    let valid = col_idx < num_cols
                        && cell.grid_span >= 1
                        && prev_active[col_idx] == Some(cell.grid_span);
                    if valid {
                        curr_active[col_idx] = Some(cell.grid_span);
                    } else {
                        violations.push(ValidationViolation {
                            rule: "V-08",
                            detail: format!(
                                "Hàng {row_idx} cột {col_idx} có v_merge=continue không khớp hàng trên"
                            ),
                        });
                    }
                }
                _ => {}
            }
            col_idx = col_idx.saturating_add(cell.grid_span as usize);
        }

        if span_sum as usize != num_cols {
            violations.push(ValidationViolation {
                rule: "V-08",
                detail: format!(
                    "Hàng {row_idx} có tổng grid_span = {span_sum} != số cột {num_cols}"
                ),
            });
        }
        prev_active = curr_active;
    }
}

fn check_text_cleanliness(text: &str, violations: &mut Vec<ValidationViolation>) {
    let lower = text.to_ascii_lowercase();
    for forbidden in ["<w:", "<table", "**", "```"] {
        if lower.contains(forbidden) {
            violations.push(ValidationViolation {
                rule: "V-11",
                detail: format!("Văn bản chứa chuỗi rác không cho phép '{forbidden}'"),
            });
        }
    }
    for ch in text.chars() {
        if ch.is_control() && ch != '\t' && ch != '\n' {
            violations.push(ValidationViolation {
                rule: "V-11",
                detail: format!("Ký tự điều khiển không hợp lệ U+{:04X}", ch as u32),
            });
            break;
        }
    }
}

fn extract_ai_blocks_text(blocks: &[AiBlock]) -> String {
    let mut out = String::new();
    for b in blocks {
        match b {
            AiBlock::Paragraph(p) => {
                extract_ai_inlines_text(&p.inlines, &mut out);
                out.push('\n');
            }
            AiBlock::Table(t) => {
                for r in &t.rows {
                    for c in &r.cells {
                        out.push_str(&extract_ai_blocks_text(&c.blocks));
                        out.push(' ');
                    }
                }
            }
            AiBlock::ImageRef { .. } | AiBlock::EquationRef { .. } | AiBlock::PageBreak { .. } => {}
        }
    }
    out
}

fn extract_ai_inlines_text(inlines: &[AiInline], out: &mut String) {
    for il in inlines {
        match il {
            AiInline::Text { text, .. } => out.push_str(text),
            AiInline::LineBreak | AiInline::Tab => out.push(' '),
            AiInline::Link { children, .. } => extract_ai_inlines_text(children, out),
            AiInline::ImageRef { .. } | AiInline::EquationRef { .. } => {}
        }
    }
}

/// So sánh đa tập từ sau chuẩn hóa Unicode NFC + lowercase (V-07).
pub fn word_multiset_diff(req: &str, resp: &str, strip_list_markers: bool) -> (usize, usize) {
    let req_tokens = tokenize_words(req, strip_list_markers);
    let resp_tokens = tokenize_words(resp, strip_list_markers);
    let total = req_tokens.len();

    let mut counts: HashMap<String, isize> = HashMap::new();
    for w in req_tokens {
        *counts.entry(w).or_insert(0) += 1;
    }
    for w in resp_tokens {
        *counts.entry(w).or_insert(0) -= 1;
    }
    let diff: usize = counts.values().map(|v| v.unsigned_abs()).sum();
    (diff, total)
}

fn tokenize_words(text: &str, strip_list_markers: bool) -> Vec<String> {
    let nfc: String = text.nfc().collect();
    let mut tokens = Vec::new();

    for line in nfc.lines() {
        let mut effective = line.trim();
        if strip_list_markers {
            effective = strip_leading_list_token(effective);
        }
        let mut cur = String::new();
        for ch in effective.chars() {
            if ch.is_alphanumeric() {
                for lc in ch.to_lowercase() {
                    cur.push(lc);
                }
            } else if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
        }
        if !cur.is_empty() {
            tokens.push(cur);
        }
    }

    tokens
}

fn strip_leading_list_token(s: &str) -> &str {
    for prefix in ["- ", "• ", "– ", "* ", "+ "] {
        if let Some(rest) = s.strip_prefix(prefix) {
            return rest;
        }
    }
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let mut i = 0;
    while i < chars.len() && chars[i].1.is_ascii_digit() {
        i += 1;
    }
    if i > 0 && i + 1 < chars.len() && matches!(chars[i].1, '.' | ')') && chars[i + 1].1 == ' ' {
        return &s[chars[i + 1].0 + 1..];
    }
    if chars.len() >= 3
        && chars[0].1.is_ascii_alphabetic()
        && matches!(chars[1].1, '.' | ')')
        && chars[2].1 == ' '
    {
        return &s[chars[2].0 + 1..];
    }
    s
}
