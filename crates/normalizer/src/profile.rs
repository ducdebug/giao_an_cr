use docx_writer::WriteProfile;
use serde::{Deserialize, Serialize};

/// Hồ sơ định dạng chuẩn (SRS Mục 4.5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NormalizationProfile {
    pub page_width_cm: f32,
    pub page_height_cm: f32,
    pub margin_top_cm: f32,
    pub margin_bottom_cm: f32,
    pub margin_left_cm: f32,
    pub margin_right_cm: f32,
    pub body_font: String,
    pub body_font_size_pt: f32,
    pub table_font_size_pt: f32,
    pub line_spacing: f32,
    pub space_after_pt: f32,
    pub table_space_after_pt: f32,
    pub ipa_fallback_font: String,
    pub max_image_height_cm: f32,
    pub strip_page_breaks: bool,
    #[serde(default)]
    pub author: String,
}

impl Default for NormalizationProfile {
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
            max_image_height_cm: 12.0,
            strip_page_breaks: true,
            author: String::new(),
        }
    }
}

impl NormalizationProfile {
    pub fn content_width_emu(&self) -> u64 {
        let cm = (self.page_width_cm - self.margin_left_cm - self.margin_right_cm).max(5.0);
        (f64::from(cm) * 360_000.0).round() as u64
    }

    pub fn max_image_height_emu(&self) -> u64 {
        (f64::from(self.max_image_height_cm.max(2.0)) * 360_000.0).round() as u64
    }

    pub fn to_write_profile(&self, title: &str) -> WriteProfile {
        WriteProfile {
            page_width_cm: self.page_width_cm,
            page_height_cm: self.page_height_cm,
            margin_top_cm: self.margin_top_cm,
            margin_bottom_cm: self.margin_bottom_cm,
            margin_left_cm: self.margin_left_cm,
            margin_right_cm: self.margin_right_cm,
            body_font: self.body_font.clone(),
            body_font_size_pt: self.body_font_size_pt,
            table_font_size_pt: self.table_font_size_pt,
            line_spacing: self.line_spacing,
            space_after_pt: self.space_after_pt,
            table_space_after_pt: self.table_space_after_pt,
            ipa_fallback_font: self.ipa_fallback_font.clone(),
            author: self.author.clone(),
            title: title.to_string(),
        }
    }
}
