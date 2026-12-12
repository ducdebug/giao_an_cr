use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Lỗi khi kiểm tra sơ bộ hoặc phân tích file `.docx` (SRS Mục 8: EX-01..EX-15, NFR-S-06).
#[derive(Debug, Error)]
pub enum DocxReadError {
    #[error("EX-01: File '{file_name}' là định dạng Word cũ (.doc)")]
    LegacyDocFormat { file_name: String },

    #[error("EX-02: File '{file_name}' không phải giáo án Word (.docx)")]
    NotAWordFile { file_name: String },

    #[error("EX-03: File '{file_name}' bị hỏng hoặc không phải gói OOXML hợp lệ: {detail}")]
    CorruptedZip { file_name: String, detail: String },

    #[error("EX-04: File '{file_name}' đang được đặt mật khẩu bảo vệ")]
    PasswordProtected { file_name: String },

    #[error("EX-05: File '{file_name}' quá lớn ({size_mb} MB > 100 MB)")]
    FileTooLarge { file_name: String, size_mb: u64 },

    #[error("NFR-S-06: File '{file_name}' vượt ngưỡng an toàn giải nén: {reason}")]
    ZipBombDetected { file_name: String, reason: String },

    #[error("EX-08: File '{file_name}' đang bị khóa bởi ứng dụng khác")]
    FileLocked { file_name: String },

    #[error("Lỗi đọc file '{file_name}': {source}")]
    Io {
        file_name: String,
        #[source]
        source: std::io::Error,
    },

    #[error("Lỗi phân tích XML trong '{part}': {detail}")]
    XmlParse { part: String, detail: String },

    #[error("Vi phạm bất biến IR sau khi đọc file: {detail}")]
    InvariantFailed { detail: String },
}

impl DocxReadError {
    /// Mã lỗi chuẩn để lớp Tauri chuyển sang `UiError`.
    pub fn code(&self) -> &'static str {
        match self {
            Self::LegacyDocFormat { .. } => "EX-01",
            Self::NotAWordFile { .. } => "EX-02",
            Self::CorruptedZip { .. } => "EX-03",
            Self::PasswordProtected { .. } => "EX-04",
            Self::FileTooLarge { .. } => "EX-05",
            Self::ZipBombDetected { .. } => "NFR-S-06",
            Self::FileLocked { .. } => "EX-08",
            Self::Io { .. } => "IO_ERROR",
            Self::XmlParse { .. } => "EX-12",
            Self::InvariantFailed { .. } => "INV_ERROR",
        }
    }

    /// Thông điệp tiếng Việt thân thiện cho người dùng chính (SRS Mục 8).
    pub fn message_vi(&self) -> String {
        match self {
            Self::LegacyDocFormat { file_name } => format!(
                "File '{file_name}' là định dạng Word cũ nên chưa đọc được. Cô hãy mở file bằng Word → bấm Tệp → Lưu thành → chọn kiểu Tài liệu Word (*.docx), rồi chọn lại file mới nhé."
            ),
            Self::NotAWordFile { file_name } => format!(
                "File '{file_name}' không phải giáo án Word nên máy chưa đọc được. Cô chọn file có đuôi .docx nhé."
            ),
            Self::CorruptedZip { file_name, .. } => format!(
                "File '{file_name}' có vẻ bị hỏng hoặc không phải file Word thật. Cô thử mở bằng Word xem có được không nhé."
            ),
            Self::PasswordProtected { file_name } => format!(
                "File '{file_name}' đang được khóa mật khẩu. Cô mở bằng Word, gỡ mật khẩu rồi lưu lại nhé."
            ),
            Self::FileTooLarge { file_name, .. } => format!(
                "File '{file_name}' quá lớn (trên 100 MB) nên máy không mở được. Cô chia nhỏ bớt file trước khi ghép nhé."
            ),
            Self::ZipBombDetected { file_name, .. } => format!(
                "File '{file_name}' có cấu trúc nén bất thường nên máy đã chặn để bảo đảm an toàn."
            ),
            Self::FileLocked { file_name } => format!(
                "Máy chưa đọc được file '{file_name}' vì Word đang mở nó. Cô đóng file trong Word rồi bấm 'Thử lại'."
            ),
            Self::Io { file_name, .. } => format!(
                "Máy không đọc được file '{file_name}'. Cô kiểm tra xem file có còn trên máy hoặc đã tải về từ OneDrive chưa nhé."
            ),
            Self::XmlParse { .. } | Self::InvariantFailed { .. } => {
                "Có trục trặc nhỏ khi đọc file giáo án. File gốc của cô vẫn hoàn toàn an toàn."
                    .to_string()
            }
        }
    }
}

/// Cảnh báo không nghiêm trọng phát sinh trong quá trình đọc file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadWarning {
    pub code: String,
    pub block_id: Option<String>,
    pub message_vi: String,
}
