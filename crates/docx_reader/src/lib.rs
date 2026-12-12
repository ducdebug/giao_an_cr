pub mod document;
pub mod error;
pub mod inspect;
pub mod media;
pub mod numbering;
pub mod rels;
pub mod styles;

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use ir::IrDocument;
use zip::ZipArchive;

pub use error::{DocxReadError, ReadWarning};
pub use inspect::{PreflightInfo, preflight_check};

use crate::document::{DocParseContext, parse_document_xml};
use crate::inspect::{map_io_error, validate_zip_archive};
use crate::media::extract_media;
use crate::numbering::parse_numbering;
use crate::rels::parse_rels;
use crate::styles::StyleMap;

/// Kết quả phân tích một file `.docx` sang `IrDocument`.
#[derive(Debug, Clone)]
pub struct ReadDocxOutput {
    pub doc: IrDocument,
    pub warnings: Vec<ReadWarning>,
    pub sha256: String,
    pub estimated_pages: u32,
}

/// Tùy chọn đọc file `.docx`.
#[derive(Debug, Clone, Default)]
pub struct ReadOptions {
    /// Tiền tố gắn vào BlockId / AssetId / ListId (ví dụ `"S1-"`).
    pub id_prefix: String,
    /// Thư mục lưu các tệp ảnh trích xuất (nếu `None`, dùng thư mục tạm hệ thống).
    pub assets_dir: Option<PathBuf>,
}

/// Đọc và phân tích file `.docx` theo tùy chọn mặc định.
pub fn read_docx(path: &Path) -> Result<ReadDocxOutput, DocxReadError> {
    read_docx_with_options(path, &ReadOptions::default())
}

/// Đọc và phân tích file `.docx` với tiền tố ID và thư mục lưu ảnh chỉ định.
pub fn read_docx_with_options(
    path: &Path,
    options: &ReadOptions,
) -> Result<ReadDocxOutput, DocxReadError> {
    let preflight = preflight_check(path)?;
    let file_name = preflight.file_name.clone();

    let file = File::open(path).map_err(|e| map_io_error(&file_name, e))?;
    let mut archive = ZipArchive::new(file).map_err(|e| DocxReadError::CorruptedZip {
        file_name: file_name.clone(),
        detail: e.to_string(),
    })?;

    // Bảo đảm kiểm tra ZIP bomb một lần nữa trước khi giải nén
    validate_zip_archive(&file_name, &mut archive)?;

    let rels_xml = read_zip_text_optional(&mut archive, "word/_rels/document.xml.rels");
    let styles_xml = read_zip_text_optional(&mut archive, "word/styles.xml");
    let numbering_xml = read_zip_text_optional(&mut archive, "word/numbering.xml");
    let doc_xml = read_zip_text_required(&mut archive, "word/document.xml", &file_name)?;

    let rels = rels_xml.as_deref().map(parse_rels).unwrap_or_default();
    let styles = styles_xml
        .as_deref()
        .map(StyleMap::parse)
        .unwrap_or_default();
    let numbering = numbering_xml
        .as_deref()
        .map(|x| parse_numbering(x, &options.id_prefix))
        .unwrap_or_default();

    let assets_dir = options.assets_dir.clone().unwrap_or_else(|| {
        std::env::temp_dir()
            .join("ghep_giao_an_assets")
            .join(&preflight.sha256[..16.min(preflight.sha256.len())])
    });
    let media_map = extract_media(&mut archive, &assets_dir, &options.id_prefix, &file_name)?;

    let mut ctx = DocParseContext::new(&options.id_prefix, &rels, &styles, &numbering, &media_map);
    ctx.warnings.extend(preflight.warnings);

    if preflight.has_macros {
        tracing::info!(file = %file_name, "EX-32: Bỏ qua macro VBA trong file nguồn");
    }

    let doc = parse_document_xml(&doc_xml, &mut ctx)?;

    // Bắt buộc kiểm tra 8 bất biến IR trước khi trả về
    if let Err(violations) = doc.validate_invariants() {
        let detail = violations
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join("; ");
        return Err(DocxReadError::InvariantFailed { detail });
    }

    // Ước lượng lại số trang chính xác hơn từ tổng ký tự
    let stats = doc.stats();
    let estimated_pages = ((stats.total_non_whitespace_chars / 2200) as u32)
        .max(preflight.estimated_pages)
        .max(1);

    Ok(ReadDocxOutput {
        doc,
        warnings: ctx.warnings,
        sha256: preflight.sha256,
        estimated_pages,
    })
}

fn read_zip_text_optional<R: Read + std::io::Seek>(
    archive: &mut ZipArchive<R>,
    name: &str,
) -> Option<String> {
    let mut entry = archive.by_name(name).ok()?;
    let mut content = String::new();
    entry.read_to_string(&mut content).ok()?;
    Some(content)
}

fn read_zip_text_required<R: Read + std::io::Seek>(
    archive: &mut ZipArchive<R>,
    name: &str,
    file_name: &str,
) -> Result<String, DocxReadError> {
    let mut entry = archive
        .by_name(name)
        .map_err(|e| DocxReadError::CorruptedZip {
            file_name: file_name.to_string(),
            detail: format!("Không tìm thấy {name}: {e}"),
        })?;
    let mut content = String::new();
    entry
        .read_to_string(&mut content)
        .map_err(|e| DocxReadError::CorruptedZip {
            file_name: file_name.to_string(),
            detail: format!("Không đọc được UTF-8 trong {name}: {e}"),
        })?;
    Ok(content)
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use std::fs;
    use std::io::Write;

    use ir::{Block, OriginHint};
    use zip::CompressionMethod;
    use zip::write::SimpleFileOptions;

    use super::*;

    fn write_minimal_docx(path: &Path, doc_xml: &str, rels_xml: Option<&str>) {
        let f = File::create(path).expect("create docx");
        let mut z = zip::ZipWriter::new(f);
        let opt = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        z.start_file("word/document.xml", opt).expect("start doc");
        z.write_all(doc_xml.as_bytes()).expect("write doc");
        if let Some(rels) = rels_xml {
            z.start_file("word/_rels/document.xml.rels", opt)
                .expect("start rels");
            z.write_all(rels.as_bytes()).expect("write rels");
        }
        z.finish().expect("finish zip");
    }

    #[test]
    fn detects_legacy_doc_and_password_protected_ole2() {
        let dir = tempfile::tempdir().expect("tempdir");

        // EX-01: file .doc (OLE2 không có EncryptionInfo)
        let doc_path = dir.path().join("old.doc");
        let mut ole = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
        ole.extend_from_slice(&[0u8; 64]);
        fs::write(&doc_path, &ole).expect("write old.doc");
        assert!(matches!(
            preflight_check(&doc_path),
            Err(DocxReadError::LegacyDocFormat { .. })
        ));

        // EX-04: file .docx có mật khẩu (OLE2 chứa UTF-16LE "EncryptionInfo")
        let enc_path = dir.path().join("secret.docx");
        let mut enc = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
        enc.extend_from_slice(b"E\0n\0c\0r\0y\0p\0t\0i\0o\0n\0I\0n\0f\0o");
        fs::write(&enc_path, &enc).expect("write secret.docx");
        assert!(matches!(
            preflight_check(&enc_path),
            Err(DocxReadError::PasswordProtected { .. })
        ));
    }

    #[test]
    fn rejects_corrupted_zip_and_zip_bomb() {
        let dir = tempfile::tempdir().expect("tempdir");

        // EX-03: ZIP hỏng
        let bad = dir.path().join("bad.docx");
        fs::write(&bad, b"not a zip file").expect("write bad");
        assert!(matches!(
            preflight_check(&bad),
            Err(DocxReadError::CorruptedZip { .. })
        ));

        // NFR-S-06: ZIP bomb (1 MB số 0 nén lại < 2 KB => ratio > 500:1)
        let bomb = dir.path().join("bomb.docx");
        let f = File::create(&bomb).expect("create bomb");
        let mut z = zip::ZipWriter::new(f);
        let opt = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        z.start_file("word/document.xml", opt).expect("doc");
        z.write_all(b"<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body/></w:document>")
            .expect("write doc");
        z.start_file("word/zero_bomb.bin", opt).expect("bomb");
        z.write_all(&vec![0u8; 1024 * 1024]).expect("write bomb");
        z.finish().expect("finish bomb");

        assert!(matches!(
            preflight_check(&bomb),
            Err(DocxReadError::ZipBombDetected { .. })
        ));
    }

    #[test]
    fn parses_track_changes_textbox_and_repairs_broken_table() {
        let dir = tempfile::tempdir().expect("tempdir");
        let p = dir.path().join("complex.docx");
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"
            xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <w:body>
    <w:p>
      <w:r><w:t>Hello </w:t></w:r>
      <w:ins><w:r><w:t>kept</w:t></w:r></w:ins>
      <w:del><w:r><w:delText>removed</w:delText></w:r></w:del>
    </w:p>
    <w:p>
      <w:r>
        <w:drawing>
          <wps:txbx>
            <w:txbxContent>
              <w:p><w:r><w:t>Inside TextBox</w:t></w:r></w:p>
            </w:txbxContent>
          </wps:txbx>
        </w:drawing>
      </w:r>
    </w:p>
    <w:tbl>
      <w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid>
      <w:tr>
        <w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p><w:r><w:t>Orphan continue</w:t></w:r></w:p></w:tc>
      </w:tr>
    </w:tbl>
  </w:body>
</w:document>"#;
        write_minimal_docx(&p, xml, None);

        let out = read_docx(&p).expect("read complex");
        assert_eq!(out.doc.validate_invariants(), Ok(()));
        let txt = out.doc.plain_text();
        assert!(txt.contains("Hello kept"));
        assert!(!txt.contains("removed"));
        assert!(txt.contains("Inside TextBox"));
        assert!(out.warnings.iter().any(|w| w.code == "EX-13"));
        assert!(out.doc.blocks.iter().any(|b| matches!(
            b,
            Block::Paragraph(para) if para.origin == Some(OriginHint::TextboxConverted)
        )));
    }
}
