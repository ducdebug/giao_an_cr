use std::collections::HashMap;
use std::fs;
use std::io::{Read, Seek};
use std::path::Path;

use ir::Asset;
use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::error::DocxReadError;

/// Trích toàn bộ ảnh trong `word/media/*` ra `assets_dir` (khử trùng lặp theo SHA-256),
/// trả về map `normalized_zip_path` (ví dụ `media/image1.png`) → `Asset`.
pub fn extract_media<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    assets_dir: &Path,
    id_prefix: &str,
    file_name: &str,
) -> Result<HashMap<String, Asset>, DocxReadError> {
    fs::create_dir_all(assets_dir).map_err(|e| DocxReadError::Io {
        file_name: file_name.to_string(),
        source: e,
    })?;

    let mut media_map = HashMap::new();
    let mut asset_counter: usize = 0;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| DocxReadError::CorruptedZip {
                file_name: file_name.to_string(),
                detail: e.to_string(),
            })?;

        let raw_name = entry.name().replace('\\', "/");
        let lower = raw_name.to_ascii_lowercase();
        if !lower.starts_with("word/media/") || entry.is_dir() {
            continue;
        }

        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry
            .read_to_end(&mut bytes)
            .map_err(|e| DocxReadError::Io {
                file_name: file_name.to_string(),
                source: e,
            })?;

        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        let sha256 = hex::encode(hasher.finalize());

        let (mime, ext) = detect_mime_and_ext(&raw_name, &bytes);
        let (px_w, px_h) = detect_image_dimensions(&bytes);

        let disk_file = assets_dir.join(format!("{sha256}.{ext}"));
        if !disk_file.exists() {
            fs::write(&disk_file, &bytes).map_err(|e| DocxReadError::Io {
                file_name: file_name.to_string(),
                source: e,
            })?;
        }

        asset_counter += 1;
        let asset_id = format!("{id_prefix}A{asset_counter:04}");
        let rel_key = raw_name
            .strip_prefix("word/")
            .unwrap_or(&raw_name)
            .to_ascii_lowercase();

        media_map.insert(
            rel_key,
            Asset {
                id: asset_id,
                mime: mime.to_string(),
                sha256,
                bytes_path: disk_file.to_string_lossy().into_owned(),
                px_w,
                px_h,
            },
        );
    }

    Ok(media_map)
}

fn detect_mime_and_ext(path: &str, bytes: &[u8]) -> (&'static str, &'static str) {
    if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        return ("image/png", "png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return ("image/jpeg", "jpg");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return ("image/gif", "gif");
    }
    if bytes.starts_with(b"BM") {
        return ("image/bmp", "bmp");
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return ("image/webp", "webp");
    }

    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "png" => ("image/png", "png"),
        "jpg" | "jpeg" => ("image/jpeg", "jpg"),
        "gif" => ("image/gif", "gif"),
        "bmp" => ("image/bmp", "bmp"),
        "webp" => ("image/webp", "webp"),
        "emf" => ("image/x-emf", "emf"),
        "wmf" => ("image/x-wmf", "wmf"),
        "tif" | "tiff" => ("image/tiff", "tiff"),
        "svg" => ("image/svg+xml", "svg"),
        _ => ("application/octet-stream", "bin"),
    }
}

/// Đọc kích thước pixel cơ bản của PNG / JPEG / GIF / BMP (không cần crate image nặng).
pub fn detect_image_dimensions(bytes: &[u8]) -> (u32, u32) {
    // PNG: 8-byte signature + 4-byte len + 4-byte "IHDR" + 4-byte width + 4-byte height
    if bytes.len() >= 24 && bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        return (w, h);
    }

    // GIF: 6-byte header + u16 LE width + u16 LE height
    if bytes.len() >= 10 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        let w = u32::from(u16::from_le_bytes([bytes[6], bytes[7]]));
        let h = u32::from(u16::from_le_bytes([bytes[8], bytes[9]]));
        return (w, h);
    }

    // BMP: DIB header starts at offset 14; width at 18..22, height at 22..26
    if bytes.len() >= 26 && bytes.starts_with(b"BM") {
        let w = i32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]).unsigned_abs();
        let h = i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]).unsigned_abs();
        return (w, h);
    }

    // JPEG: scan markers for SOF0..SOF3
    if bytes.len() >= 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        let mut idx = 2;
        while idx + 4 < bytes.len() {
            if bytes[idx] != 0xFF {
                idx += 1;
                continue;
            }
            while idx < bytes.len() && bytes[idx] == 0xFF {
                idx += 1;
            }
            if idx >= bytes.len() {
                break;
            }
            let marker = bytes[idx];
            idx += 1;
            if marker == 0xD9 || marker == 0xDA {
                break;
            }
            if idx + 2 > bytes.len() {
                break;
            }
            let seg_len = u16::from_be_bytes([bytes[idx], bytes[idx + 1]]) as usize;
            if seg_len < 2 || idx + seg_len > bytes.len() {
                break;
            }
            if matches!(marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF)
                && seg_len >= 7
            {
                let h = u32::from(u16::from_be_bytes([bytes[idx + 3], bytes[idx + 4]]));
                let w = u32::from(u16::from_be_bytes([bytes[idx + 5], bytes[idx + 6]]));
                return (w, h);
            }
            idx += seg_len;
        }
    }

    (0, 0)
}
