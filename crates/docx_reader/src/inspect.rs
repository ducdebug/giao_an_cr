use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::error::{DocxReadError, ReadWarning};

pub const MAX_FILE_SIZE_BYTES: u64 = 100 * 1024 * 1024; // 100 MB (EX-05)
pub const WARN_FILE_SIZE_BYTES: u64 = 30 * 1024 * 1024; // 30 MB (EX-05)
pub const MAX_ZIP_ENTRIES: usize = 5_000; // NFR-S-06
pub const MAX_UNCOMPRESSED_BYTES: u64 = 200 * 1024 * 1024; // 200 MB (NFR-S-06)
pub const MAX_COMPRESSION_RATIO: u64 = 100; // 100:1 (NFR-S-06)
const RATIO_CHECK_MIN_UNCOMPRESSED: u64 = 64 * 1024; // Tránh báo giả trên XML rất nhỏ

const OLE2_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const ZIP_LOCAL_MAGIC: [u8; 4] = [0x50, 0x4B, 0x03, 0x04];
const ZIP_EMPTY_MAGIC: [u8; 4] = [0x50, 0x4B, 0x05, 0x06];

/// Kết quả kiểm tra sơ bộ file nguồn (FR-1-07).
#[derive(Debug, Clone)]
pub struct PreflightInfo {
    pub file_name: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub estimated_pages: u32,
    pub has_macros: bool,
    pub warnings: Vec<ReadWarning>,
}

/// Kiểm tra sơ bộ tính hợp lệ, bảo mật (chống ZIP bomb, phát hiện .doc/mật khẩu) và tính SHA-256.
pub fn preflight_check(path: &Path) -> Result<PreflightInfo, DocxReadError> {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("khong-ten")
        .to_string();

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let mut file = File::open(path).map_err(|e| map_io_error(&file_name, e))?;
    let metadata = file.metadata().map_err(|e| map_io_error(&file_name, e))?;
    let size_bytes = metadata.len();

    if size_bytes > MAX_FILE_SIZE_BYTES {
        return Err(DocxReadError::FileTooLarge {
            file_name,
            size_mb: size_bytes / (1024 * 1024),
        });
    }

    let mut header = [0u8; 8];
    let header_len = file
        .read(&mut header)
        .map_err(|e| map_io_error(&file_name, e))?;

    if header_len >= 8 && header == OLE2_MAGIC {
        // Phân biệt file .docx đặt mật khẩu (chứa stream EncryptionInfo) vs file .doc cũ
        if contains_encryption_info(&mut file).unwrap_or(false) {
            return Err(DocxReadError::PasswordProtected { file_name });
        }
        return Err(DocxReadError::LegacyDocFormat { file_name });
    }

    if ext == "doc" {
        return Err(DocxReadError::LegacyDocFormat { file_name });
    }

    if !matches!(ext.as_str(), "docx" | "docm" | "dotx" | "") {
        return Err(DocxReadError::NotAWordFile { file_name });
    }

    if header_len < 4 || (header[..4] != ZIP_LOCAL_MAGIC && header[..4] != ZIP_EMPTY_MAGIC) {
        return Err(DocxReadError::CorruptedZip {
            file_name,
            detail: "Không có chữ ký ZIP hợp lệ".to_string(),
        });
    }

    // Tính SHA-256 toàn bộ file
    file.seek(SeekFrom::Start(0))
        .map_err(|e| map_io_error(&file_name, e))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| map_io_error(&file_name, e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let sha256 = hex::encode(hasher.finalize());

    // Mở ZIP kiểm tra metadata chống ZIP bomb trước khi giải nén
    file.seek(SeekFrom::Start(0))
        .map_err(|e| map_io_error(&file_name, e))?;
    let mut archive = ZipArchive::new(file).map_err(|e| DocxReadError::CorruptedZip {
        file_name: file_name.clone(),
        detail: e.to_string(),
    })?;

    let (has_macros, doc_xml_size) = validate_zip_archive(&file_name, &mut archive)?;

    let mut warnings = Vec::new();
    if size_bytes > WARN_FILE_SIZE_BYTES {
        warnings.push(ReadWarning {
            code: "EX-05".to_string(),
            block_id: None,
            message_vi: "File này khá lớn, máy có thể xử lý chậm một chút.".to_string(),
        });
    }

    // Ước lượng sơ bộ số trang dựa trên kích thước document.xml (trung bình ~18 KB XML/trang)
    let estimated_pages = ((doc_xml_size / 18_000) as u32).max(1);

    Ok(PreflightInfo {
        file_name,
        size_bytes,
        sha256,
        estimated_pages,
        has_macros,
        warnings,
    })
}

/// Kiểm tra metadata toàn bộ entry trong ZIP (NFR-S-06).
pub(crate) fn validate_zip_archive<R: Read + Seek>(
    file_name: &str,
    archive: &mut ZipArchive<R>,
) -> Result<(bool, u64), DocxReadError> {
    if archive.len() > MAX_ZIP_ENTRIES {
        return Err(DocxReadError::ZipBombDetected {
            file_name: file_name.to_string(),
            reason: format!(
                "Quá nhiều mục trong ZIP ({} > {MAX_ZIP_ENTRIES})",
                archive.len()
            ),
        });
    }

    let mut total_uncompressed: u64 = 0;
    let mut has_document_xml = false;
    let mut has_macros = false;
    let mut doc_xml_size: u64 = 0;

    for i in 0..archive.len() {
        let entry = archive
            .by_index_raw(i)
            .map_err(|e| DocxReadError::CorruptedZip {
                file_name: file_name.to_string(),
                detail: e.to_string(),
            })?;

        let uncompressed = entry.size();
        let compressed = entry.compressed_size();

        total_uncompressed = total_uncompressed.saturating_add(uncompressed);
        if total_uncompressed > MAX_UNCOMPRESSED_BYTES {
            return Err(DocxReadError::ZipBombDetected {
                file_name: file_name.to_string(),
                reason: format!(
                    "Tổng dung lượng giải nén vượt 200 MB ({} bytes)",
                    total_uncompressed
                ),
            });
        }

        if uncompressed >= RATIO_CHECK_MIN_UNCOMPRESSED {
            let ratio = uncompressed.checked_div(compressed).unwrap_or(u64::MAX);
            if ratio > MAX_COMPRESSION_RATIO {
                return Err(DocxReadError::ZipBombDetected {
                    file_name: file_name.to_string(),
                    reason: format!(
                        "Mục '{}' có tỉ lệ nén bất thường ({ratio}:1 > {MAX_COMPRESSION_RATIO}:1)",
                        entry.name()
                    ),
                });
            }
        }

        let name_lower = entry.name().to_ascii_lowercase();
        if name_lower == "word/document.xml" {
            has_document_xml = true;
            doc_xml_size = uncompressed;
        } else if name_lower.contains("vbaproject.bin") {
            has_macros = true;
        }
    }

    if !has_document_xml {
        return Err(DocxReadError::CorruptedZip {
            file_name: file_name.to_string(),
            detail: "Thiếu word/document.xml".to_string(),
        });
    }

    Ok((has_macros, doc_xml_size))
}

fn contains_encryption_info(file: &mut File) -> std::io::Result<bool> {
    // Trong gói OLE2 của Office mã hóa mật khẩu, tên stream UTF-16LE "EncryptionInfo" xuất hiện trong directory entries.
    const NEEDLE: &[u8] = b"E\0n\0c\0r\0y\0p\0t\0i\0o\0n\0I\0n\0f\0o";
    file.seek(SeekFrom::Start(0))?;
    let mut data = Vec::new();
    // Đọc tối đa 2 MB đầu để tránh ngốn RAM
    file.take(2 * 1024 * 1024).read_to_end(&mut data)?;
    Ok(data.windows(NEEDLE.len()).any(|w| w == NEEDLE))
}

pub(crate) fn map_io_error(file_name: &str, err: std::io::Error) -> DocxReadError {
    // Mã lỗi Windows ERROR_SHARING_VIOLATION (32) / ERROR_LOCK_VIOLATION (33)
    if matches!(err.raw_os_error(), Some(32) | Some(33)) {
        return DocxReadError::FileLocked {
            file_name: file_name.to_string(),
        };
    }
    DocxReadError::Io {
        file_name: file_name.to_string(),
        source: err,
    }
}
