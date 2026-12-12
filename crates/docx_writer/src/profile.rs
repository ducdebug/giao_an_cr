use serde::{Deserialize, Serialize};

/// Hồ sơ định dạng xuất file `.docx` (SRS Mục 4.5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WriteProfile {
    /// Khổ giấy rộng (cm) — mặc định A4 = 21.0 cm.
    pub page_width_cm: f32,
    /// Khổ giấy cao (cm) — mặc định A4 = 29.7 cm.
    pub page_height_cm: f32,
    pub margin_top_cm: f32,
    pub margin_bottom_cm: f32,
    pub margin_left_cm: f32,
    pub margin_right_cm: f32,
    /// Font thân bài mặc định ("Times New Roman").
    pub body_font: String,
    /// Cỡ chữ thân bài (pt) — mặc định 14 pt.
    pub body_font_size_pt: f32,
    /// Cỡ chữ trong bảng (pt) — mặc định 13 pt.
    pub table_font_size_pt: f32,
    /// Giãn dòng — mặc định 1.15.
    pub line_spacing: f32,
    /// Khoảng cách sau đoạn thường (pt) — mặc định 6 pt.
    pub space_after_pt: f32,
    /// Khoảng cách sau đoạn trong bảng (pt) — mặc định 2 pt.
    pub table_space_after_pt: f32,
    /// Font dự phòng cho ký tự phiên âm IPA.
    pub ipa_fallback_font: String,
    /// Tên tác giả (tên giáo viên) ghi vào `docProps/core.xml`.
    pub author: String,
    /// Tiêu đề tài liệu ghi vào `docProps/core.xml`.
    pub title: String,
}

impl Default for WriteProfile {
    fn default() -> Self {
        Self {
            page_width_cm: 21.0,
            page_height_cm: 29.7,
            margin_top_cm: 2.0,
            margin_bottom_cm: 2.0,
            margin_left_cm: 3.0,
            margin_right_cm: 2.0,
            body_font: "Times New Roman".to_string(),
            body_font_size_pt: 14.0,
            table_font_size_pt: 13.0,
            line_spacing: 1.15,
            space_after_pt: 6.0,
            table_space_after_pt: 2.0,
            ipa_fallback_font: "Segoe UI".to_string(),
            author: String::new(),
            title: "Giáo án ghép".to_string(),
        }
    }
}

impl WriteProfile {
    /// Chuyển cm → twip (1 inch = 2.54 cm = 1440 twip → 1 cm ≈ 566.929 twip).
    pub fn cm_to_twips(cm: f32) -> u32 {
        (cm * 566.929_14).round().max(0.0) as u32
    }

    /// Chuyển pt → half-point (14 pt = 28).
    pub fn pt_to_half_points(pt: f32) -> u32 {
        (pt * 2.0).round().max(2.0) as u32
    }

    /// Chuyển pt → twip (1 pt = 20 twip).
    pub fn pt_to_twips(pt: f32) -> u32 {
        (pt * 20.0).round().max(0.0) as u32
    }

    /// Chiều rộng vùng chữ (twip) = page_width - margin_left - margin_right.
    pub fn content_width_twips(&self) -> u32 {
        let total = Self::cm_to_twips(self.page_width_cm);
        let margins = Self::cm_to_twips(self.margin_left_cm + self.margin_right_cm);
        total.saturating_sub(margins).max(2880)
    }

    /// Chiều rộng vùng chữ (EMU): 1 cm = 360_000 EMU.
    pub fn content_width_emu(&self) -> u64 {
        let cm = (self.page_width_cm - self.margin_left_cm - self.margin_right_cm).max(5.0);
        (f64::from(cm) * 360_000.0).round() as u64
    }
}
