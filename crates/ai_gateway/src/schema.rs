use serde::{Deserialize, Serialize};

pub const AI_SCHEMA_VERSION: &str = "1.0";

/// Lời nhắc hệ thống theo SRS Mục 5.7.
pub const SYSTEM_PROMPT: &str = r#"Bạn là bộ sửa cấu trúc tài liệu giáo án. Bạn nhận một lát cắt tài liệu dạng JSON theo schema IR 1.0 và danh sách loại lỗi. Nhiệm vụ: sửa CẤU TRÚC để hết lỗi đã nêu.

Quy tắc bắt buộc:
1. Không thêm, bớt, dịch hay diễn đạt lại nội dung. Giữ nguyên từng từ (trừ khi issue là garbled_font: chỉ chuyển ký tự sai bảng mã/font cũ sang Unicode đúng).
2. Mỗi image_ref và equation_ref trong đầu vào phải xuất hiện đúng 1 lần ở đầu ra.
3. Không thêm định dạng font/cỡ chữ/màu. Chỉ dùng các marks cho phép: bold, italic, underline, strike, superscript, subscript, highlight.
4. Bảng: tổng grid_span mỗi hàng = số cột (grid_cols). v_merge "continue" chỉ đặt ngay dưới ô "restart"/"continue" cùng cột và cùng grid_span.
5. context_before/context_after chỉ để tham khảo, không đưa vào đầu ra.
6. Giữ id của khối/hàng/ô bạn giữ lại; khối mới đặt id = null.
7. Nếu không thể sửa an toàn, trả status "cannot_fix" và giải thích ngắn bằng tiếng Việt.
8. Chỉ trả về đúng một đối tượng JSON theo schema, không kèm văn bản hay markdown nào khác."#;

/// JSON Schema draft 2020-12 cho phản hồi AI theo SRS Phụ lục 12.2.
pub const AI_RESPONSE_SCHEMA_JSON: &str = r##"{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "$id": "ghep-giao-an/ai-response/1.0",
  "type": "object",
  "additionalProperties": false,
  "required": ["schema_version", "status", "blocks", "summary_vi"],
  "properties": {
    "schema_version": { "const": "1.0" },
    "status": { "enum": ["fixed", "no_change_needed", "cannot_fix"] },
    "summary_vi": { "type": "string", "maxLength": 200 },
    "confidence": { "type": "number", "minimum": 0, "maximum": 1 },
    "blocks": { "type": "array", "items": { "$ref": "#/$defs/block" } }
  },
  "$defs": {
    "id": { "type": ["string", "null"], "maxLength": 64 },
    "mark": { "enum": ["bold", "italic", "underline", "strike", "superscript", "subscript", "highlight"] },
    "inline": {
      "oneOf": [
        {
          "type": "object",
          "additionalProperties": false,
          "required": ["type", "text"],
          "properties": {
            "type": { "const": "text" },
            "text": { "type": "string" },
            "marks": { "type": "array", "items": { "$ref": "#/$defs/mark" }, "uniqueItems": true }
          }
        },
        {
          "type": "object",
          "additionalProperties": false,
          "required": ["type"],
          "properties": {
            "type": { "enum": ["line_break", "tab"] }
          }
        },
        {
          "type": "object",
          "additionalProperties": false,
          "required": ["type", "ref"],
          "properties": {
            "type": { "const": "image_ref" },
            "ref": { "type": "string", "pattern": "^IMG_[0-9]+$" }
          }
        },
        {
          "type": "object",
          "additionalProperties": false,
          "required": ["type", "ref"],
          "properties": {
            "type": { "const": "equation_ref" },
            "ref": { "type": "string", "pattern": "^EQ_[0-9]+$" },
            "linear_text": { "type": "string" }
          }
        },
        {
          "type": "object",
          "additionalProperties": false,
          "required": ["type", "url", "children"],
          "properties": {
            "type": { "const": "link" },
            "url": { "type": "string" },
            "children": { "type": "array", "items": { "$ref": "#/$defs/inline" } }
          }
        }
      ]
    },
    "paragraph": {
      "type": "object",
      "additionalProperties": false,
      "required": ["type", "inlines"],
      "properties": {
        "type": { "const": "paragraph" },
        "id": { "$ref": "#/$defs/id" },
        "role": { "enum": ["normal", "title", "heading1", "heading2", "heading3"] },
        "align": { "enum": ["left", "center", "right", "justify"] },
        "list": {
          "type": ["object", "null"],
          "additionalProperties": false,
          "properties": {
            "format": { "enum": ["decimal", "lower_letter", "upper_letter", "lower_roman", "upper_roman", "bullet"] },
            "level": { "type": "integer", "minimum": 0, "maximum": 8 }
          }
        },
        "inlines": { "type": "array", "items": { "$ref": "#/$defs/inline" } }
      }
    },
    "cell": {
      "type": "object",
      "additionalProperties": false,
      "required": ["grid_span", "v_merge", "blocks"],
      "properties": {
        "id": { "$ref": "#/$defs/id" },
        "grid_span": { "type": "integer", "minimum": 1, "maximum": 20 },
        "v_merge": { "enum": ["none", "restart", "continue"] },
        "blocks": { "type": "array", "minItems": 1, "items": { "$ref": "#/$defs/block" } }
      }
    },
    "table": {
      "type": "object",
      "additionalProperties": false,
      "required": ["type", "grid_cols", "rows"],
      "properties": {
        "type": { "const": "table" },
        "id": { "$ref": "#/$defs/id" },
        "grid_cols": { "type": "array", "minItems": 1, "maxItems": 20, "items": { "type": "integer", "minimum": 1 } },
        "header_rows": { "type": "integer", "minimum": 0 },
        "rows": {
          "type": "array",
          "minItems": 1,
          "items": {
            "type": "object",
            "additionalProperties": false,
            "required": ["cells"],
            "properties": {
              "id": { "$ref": "#/$defs/id" },
              "cells": { "type": "array", "minItems": 1, "items": { "$ref": "#/$defs/cell" } }
            }
          }
        }
      }
    },
    "block": {
      "oneOf": [
        { "$ref": "#/$defs/paragraph" },
        { "$ref": "#/$defs/table" },
        {
          "type": "object",
          "additionalProperties": false,
          "required": ["type", "ref"],
          "properties": {
            "type": { "const": "image_ref" },
            "id": { "$ref": "#/$defs/id" },
            "ref": { "type": "string", "pattern": "^IMG_[0-9]+$" }
          }
        },
        {
          "type": "object",
          "additionalProperties": false,
          "required": ["type", "ref"],
          "properties": {
            "type": { "const": "equation_ref" },
            "id": { "$ref": "#/$defs/id" },
            "ref": { "type": "string", "pattern": "^EQ_[0-9]+$" }
          }
        },
        {
          "type": "object",
          "additionalProperties": false,
          "required": ["type"],
          "properties": {
            "type": { "const": "page_break" },
            "id": { "$ref": "#/$defs/id" }
          }
        }
      ]
    }
  }
}"##;

/// Danh mục loại lỗi người dùng chọn ở Bước 4 (SRS Mục 5.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueType {
    BrokenTable,
    FragmentedLines,
    BrokenList,
    MessySpacing,
    BrokenTextboxOrEquation,
    GarbledFont,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiFixRequest {
    pub schema_version: String,
    pub task: String,
    pub locale: String,
    pub issue_types: Vec<IssueType>,
    pub user_note: String,
    pub constraints: AiConstraints,
    pub context_before: Vec<AiContextItem>,
    pub region: AiRegion,
    pub context_after: Vec<AiContextItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiConstraints {
    pub preserve_text: bool,
    pub allowed_block_types: Vec<String>,
    pub allowed_marks: Vec<String>,
    pub max_table_depth: usize,
    pub must_keep_refs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiContextItem {
    #[serde(rename = "type")]
    pub kind: String,
    pub role: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiRegion {
    pub blocks: Vec<AiBlock>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiResponseStatus {
    Fixed,
    NoChangeNeeded,
    CannotFix,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiFixResponse {
    pub schema_version: String,
    pub status: AiResponseStatus,
    pub blocks: Vec<AiBlock>,
    pub summary_vi: String,
    #[serde(default)]
    pub confidence: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AiBlock {
    Paragraph(AiParagraph),
    Table(AiTable),
    ImageRef {
        #[serde(default)]
        id: Option<String>,
        #[serde(rename = "ref")]
        ref_id: String,
    },
    EquationRef {
        #[serde(default)]
        id: Option<String>,
        #[serde(rename = "ref")]
        ref_id: String,
    },
    PageBreak {
        #[serde(default)]
        id: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiParagraph {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default = "default_role")]
    pub role: String,
    #[serde(default = "default_align")]
    pub align: String,
    #[serde(default)]
    pub list: Option<AiListRef>,
    pub inlines: Vec<AiInline>,
}

fn default_role() -> String {
    "normal".to_string()
}

fn default_align() -> String {
    "left".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiListRef {
    pub format: String,
    pub level: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AiInline {
    Text {
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        marks: Vec<String>,
    },
    LineBreak,
    Tab,
    ImageRef {
        #[serde(rename = "ref")]
        ref_id: String,
    },
    EquationRef {
        #[serde(rename = "ref")]
        ref_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        linear_text: Option<String>,
    },
    Link {
        url: String,
        children: Vec<AiInline>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiTable {
    #[serde(default)]
    pub id: Option<String>,
    pub grid_cols: Vec<u32>,
    #[serde(default)]
    pub header_rows: u32,
    pub rows: Vec<AiRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiRow {
    #[serde(default)]
    pub id: Option<String>,
    pub cells: Vec<AiCell>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiCell {
    #[serde(default)]
    pub id: Option<String>,
    pub grid_span: u32,
    pub v_merge: String,
    pub blocks: Vec<AiBlock>,
}
