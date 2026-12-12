use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const IR_SCHEMA_VERSION: &str = "1.0";

pub type BlockId = String;
pub type AssetId = String;
pub type EqId = String;
pub type ListId = String;

// ===== Gốc =====

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct IrDocument {
    pub schema_version: String,
    pub blocks: Vec<Block>,
    /// Bảng tài nguyên ảnh — KHÔNG bao giờ gửi dữ liệu ảnh cho AI.
    pub assets: BTreeMap<AssetId, Asset>,
    /// Bảng định nghĩa danh sách đánh số / gạch đầu dòng.
    pub lists: BTreeMap<ListId, ListDef>,
    /// Bảng công thức OMML tham chiếu bởi `Inline::InlineEquation` và `EquationBlock`.
    #[serde(default)]
    pub equations: BTreeMap<EqId, EquationData>,
}

impl Default for IrDocument {
    fn default() -> Self {
        Self {
            schema_version: IR_SCHEMA_VERSION.to_string(),
            blocks: Vec::new(),
            assets: BTreeMap::new(),
            lists: BTreeMap::new(),
            equations: BTreeMap::new(),
        }
    }
}

// ===== Khối =====

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Paragraph(Paragraph),
    Table(Table),
    Image(ImageBlock),
    Equation(EquationBlock),
    PageBreak { id: BlockId },
    Placeholder(PlaceholderBlock),
}

impl Block {
    pub fn id(&self) -> &str {
        match self {
            Self::Paragraph(p) => &p.id,
            Self::Table(t) => &t.id,
            Self::Image(img) => &img.id,
            Self::Equation(eq) => &eq.id,
            Self::PageBreak { id } => id,
            Self::Placeholder(ph) => &ph.id,
        }
    }
}

// ===== Đoạn văn & Inline =====

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Paragraph {
    pub id: BlockId,
    pub role: ParaRole,
    pub align: Align,
    pub list: Option<ListRef>,
    pub inlines: Vec<Inline>,
    pub origin: Option<OriginHint>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ParaRole {
    #[default]
    Normal,
    Title,
    Heading1,
    Heading2,
    Heading3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ListRef {
    pub list_id: ListId,
    /// Cấp danh sách hợp lệ: 0..=8.
    pub level: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OriginHint {
    TextboxConverted,
    LegacyFontConverted,
    LegacyTcvn3,
    LegacyVni,
    LegacyFontUncertain,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Inline {
    Text {
        text: String,
        #[serde(default)]
        marks: Marks,
    },
    LineBreak,
    Tab,
    InlineImage {
        asset_id: AssetId,
        width_emu: u64,
        height_emu: u64,
        alt: Option<String>,
    },
    InlineEquation {
        eq_id: EqId,
    },
    Link {
        url: String,
        children: Vec<Inline>,
    },
    /// Ký tự trong font ký hiệu (Wingdings/Symbol) cần giữ nguyên font gốc.
    Symbol {
        font: String,
        char_code: u16,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct Marks {
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
    #[serde(default)]
    pub strike: bool,
    #[serde(default)]
    pub superscript: bool,
    #[serde(default)]
    pub subscript: bool,
    #[serde(default)]
    pub highlight: Option<HighlightColor>,
}

/// Màu tô sáng chuẩn của Word (`w:highlight`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HighlightColor {
    Yellow,
    Green,
    Cyan,
    Magenta,
    Blue,
    Red,
    DarkBlue,
    DarkCyan,
    DarkGreen,
    DarkMagenta,
    DarkRed,
    DarkYellow,
    DarkGray,
    LightGray,
    Black,
}

// ===== Bảng =====

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Table {
    pub id: BlockId,
    /// Độ rộng tương đối từng cột lưới (sẽ quy về 100% khi xuất).
    pub grid_cols: Vec<u32>,
    /// Số hàng tiêu đề ở đầu bảng.
    pub header_rows: u32,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Row {
    pub id: BlockId,
    pub cells: Vec<Cell>,
    #[serde(default)]
    pub cant_split: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Cell {
    pub id: BlockId,
    /// Số cột gộp ngang (>= 1).
    pub grid_span: u32,
    pub v_merge: VMerge,
    pub v_align: VAlign,
    pub shading: Option<RgbColor>,
    /// Phải có ít nhất 1 khối (INV-06); bảng lồng tối đa 1 cấp (INV-07).
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VMerge {
    #[default]
    None,
    Restart,
    Continue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VAlign {
    #[default]
    Top,
    Center,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

// ===== Tài nguyên & Khối đặc biệt =====

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Asset {
    pub id: AssetId,
    pub mime: String,
    pub sha256: String,
    pub bytes_path: String,
    pub px_w: u32,
    pub px_h: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ImageBlock {
    pub id: BlockId,
    pub asset_id: AssetId,
    pub width_emu: u64,
    pub height_emu: u64,
    pub alt: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EquationData {
    pub eq_id: EqId,
    pub omml: String,
    pub linear_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EquationBlock {
    pub id: BlockId,
    pub eq_id: EqId,
    pub omml: String,
    pub linear_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PlaceholderBlock {
    pub id: BlockId,
    pub kind: String,
    pub text_extract: String,
    pub raw_ref: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ListDef {
    pub id: ListId,
    pub levels: Vec<ListLevel>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ListLevel {
    pub format: ListFormat,
    pub bullet_char: Option<char>,
    pub start: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ListFormat {
    Decimal,
    LowerLetter,
    UpperLetter,
    LowerRoman,
    UpperRoman,
    Bullet,
}
