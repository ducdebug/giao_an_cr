use std::path::PathBuf;

use chrono::Local;
use normalizer::NormalizationProfile;
use serde::{Deserialize, Serialize};

/// Cấu hình ứng dụng lưu tại `%LOCALAPPDATA%\GhepGiaoAn\config.json` (KHÔNG chứa API key - NFR-S-01).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    /// Tỉ lệ cỡ chữ giao diện: 100 ("Lớn"), 125 ("Rất lớn"), 150 ("Cực lớn").
    pub ui_font_scale: u32,
    /// Cách xưng hô trong giao diện ("cô" / "thầy" / "bạn" - UI-05).
    pub pronoun: String,
    /// Thư mục lưu mặc định (`Documents\Giáo án đã ghép`).
    pub default_output_dir: String,
    /// Thư mục mở file gần nhất ở Bước 1.
    pub last_open_dir: String,
    /// Tự động mở file bằng Word sau khi xuất thành công (FR-4-E-07).
    pub auto_open_after_export: bool,
    /// Hồ sơ định dạng chuẩn mặc định.
    pub profile: NormalizationProfile,
    /// Nhà cung cấp AI: `"gemini"` | `"openai"`.
    pub ai_provider: String,
    /// Endpoint API (để trống dùng endpoint chuẩn của provider).
    pub ai_endpoint: String,
    /// Tên model AI (ví dụ `"gemini-2.5-flash"` hoặc `"gpt-4o-mini"`).
    pub ai_model: String,
    /// Thời gian chờ tối đa mỗi lần gọi AI (giây, mặc định 60s).
    pub ai_timeout_secs: u64,
    /// Hạn mức số lần gọi AI mỗi ngày (FR-ST-05, mặc định 50).
    pub ai_daily_limit: u32,
    /// Số lần đã dùng AI trong ngày `ai_usage_date`.
    pub ai_used_today: u32,
    /// Ngày ghi nhận bộ đếm `YYYY-MM-DD`.
    pub ai_usage_date: String,
    /// Đã xác nhận đồng ý lần đầu gửi văn bản vùng chọn lên AI (FR-4-A-14).
    pub ai_consent_given: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        let docs_dir = default_documents_dir();
        let output_dir = docs_dir.join("Giáo án đã ghép");
        Self {
            ui_font_scale: 100,
            pronoun: "cô".to_string(),
            default_output_dir: output_dir.to_string_lossy().into_owned(),
            last_open_dir: docs_dir.to_string_lossy().into_owned(),
            auto_open_after_export: true,
            profile: NormalizationProfile::default(),
            ai_provider: "gemini".to_string(),
            ai_endpoint: String::new(),
            ai_model: "gemini-2.5-flash".to_string(),
            ai_timeout_secs: 60,
            ai_daily_limit: 50,
            ai_used_today: 0,
            ai_usage_date: Local::now().format("%Y-%m-%d").to_string(),
            ai_consent_given: false,
        }
    }
}

impl AppConfig {
    /// Đảm bảo bộ đếm AI tự reset khi sang ngày mới.
    pub fn refresh_daily_quota(&mut self) {
        let today = Local::now().format("%Y-%m-%d").to_string();
        if self.ai_usage_date != today {
            self.ai_usage_date = today;
            self.ai_used_today = 0;
        }
    }

    pub fn remaining_ai_quota(&mut self) -> u32 {
        self.refresh_daily_quota();
        self.ai_daily_limit.saturating_sub(self.ai_used_today)
    }

    pub fn increment_ai_usage(&mut self) {
        self.refresh_daily_quota();
        self.ai_used_today = self.ai_used_today.saturating_add(1);
    }
}

pub fn default_documents_dir() -> PathBuf {
    if let Some(user_dirs) = directories::UserDirs::new()
        && let Some(doc_dir) = user_dirs.document_dir()
    {
        return doc_dir.to_path_buf();
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// Kiểm tra tên file kết quả theo quy tắc Windows (FR-3-09).
pub fn validate_output_filename(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let without_ext = trimmed
        .strip_suffix(".docx")
        .or_else(|| trimmed.strip_suffix(".DOCX"))
        .unwrap_or(trimmed)
        .trim();

    if without_ext.is_empty() {
        return Err("Cô hãy nhập tên cho file giáo án nhé.".to_string());
    }
    if without_ext.chars().count() > 120 {
        return Err(
            "Tên file hơi dài (tối đa 120 ký tự). Cô đặt tên ngắn gọn hơn nhé.".to_string(),
        );
    }

    let forbidden = ['\\', '/', ':', '*', '?', '"', '<', '>', '|'];
    if let Some(bad) = without_ext.chars().find(|c| forbidden.contains(c)) {
        return Err(format!(
            "Tên file không được chứa ký tự đặc biệt '{bad}'. Cô xóa ký tự này đi nhé."
        ));
    }

    if without_ext.ends_with('.') {
        return Err("Tên file không nên kết thúc bằng dấu chấm.".to_string());
    }

    let upper = without_ext.to_ascii_uppercase();
    let reserved = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    if reserved.contains(&upper.as_str()) {
        return Err(format!(
            "Tên '{without_ext}' là tên dành riêng của máy tính Windows. Cô đặt tên khác nhé."
        ));
    }

    Ok(without_ext.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_windows_filenames() {
        assert!(validate_output_filename("Giao an ghep - 12-12-2026").is_ok());
        assert!(validate_output_filename("Unit 5?.docx").is_err());
        assert!(validate_output_filename("CON").is_err());
        assert!(validate_output_filename("   ").is_err());
    }
}
