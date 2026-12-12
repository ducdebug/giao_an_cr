use std::path::PathBuf;

use thiserror::Error;

/// Lỗi khi xuất file `.docx` (SRS Mục 8: EX-26..EX-29).
#[derive(Debug, Error)]
pub enum DocxWriteError {
    #[error("Vi phạm bất biến IR trước khi xuất: {detail}")]
    InvalidIr { detail: String },

    #[error("EX-28: Đường dẫn xuất '{path}' trùng với file nguồn")]
    SourceOverwriteBlocked { path: PathBuf },

    #[error("EX-26: Thư mục lưu không tồn tại hoặc không có quyền ghi: {detail}")]
    DestinationUnwritable { detail: String },

    #[error("Thiếu tệp ảnh nguồn '{asset_id}' tại '{path}'")]
    MissingAssetFile { asset_id: String, path: String },

    #[error("EX-29: Kiểm tra đọc lại sau khi xuất không khớp: {detail}")]
    ReadbackMismatch { detail: String },

    #[error("Lỗi ghi gói ZIP: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("Lỗi tạo XML: {0}")]
    Xml(String),

    #[error("Lỗi I/O khi xuất file: {0}")]
    Io(#[from] std::io::Error),
}

impl DocxWriteError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidIr { .. } => "INV_ERROR",
            Self::SourceOverwriteBlocked { .. } => "EX-28",
            Self::DestinationUnwritable { .. } => "EX-26",
            Self::MissingAssetFile { .. } => "ASSET_MISSING",
            Self::ReadbackMismatch { .. } => "EX-29",
            Self::Zip(_) | Self::Xml(_) => "WRITE_ERROR",
            Self::Io(e) if is_disk_full(e) => "EX-27",
            Self::Io(_) => "EX-26",
        }
    }

    pub fn message_vi(&self) -> String {
        match self {
            Self::SourceOverwriteBlocked { .. } => {
                "Không thể lưu đè lên file giáo án gốc. Cô đặt tên khác nhé.".to_string()
            }
            Self::DestinationUnwritable { .. } => {
                "Máy không lưu được vào thư mục này. Cô bấm 'Chọn nơi khác' nhé.".to_string()
            }
            Self::Io(e) if is_disk_full(e) => {
                "Ổ đĩa đã đầy nên chưa lưu được. Cô xóa bớt file không cần hoặc chọn nơi lưu khác."
                    .to_string()
            }
            Self::ReadbackMismatch { .. }
            | Self::InvalidIr { .. }
            | Self::MissingAssetFile { .. }
            | Self::Zip(_)
            | Self::Xml(_)
            | Self::Io(_) => {
                "Có trục trặc nhỏ khi lưu file. Bài của cô vẫn được giữ an toàn. Cô thử lại nhé."
                    .to_string()
            }
        }
    }
}

fn is_disk_full(e: &std::io::Error) -> bool {
    // Windows ERROR_DISK_FULL (112) / ERROR_HANDLE_DISK_FULL (39)
    matches!(e.raw_os_error(), Some(112) | Some(39))
}
