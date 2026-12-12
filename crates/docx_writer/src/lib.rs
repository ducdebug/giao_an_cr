pub mod error;
pub mod profile;
pub mod xml_gen;

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use docx_reader::read_docx;
use ir::IrDocument;
use uuid::Uuid;
use zip::CompressionMethod;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

pub use error::DocxWriteError;
pub use profile::WriteProfile;

use crate::xml_gen::{
    build_content_types_xml, build_core_props_xml, build_document_rels_xml, build_document_xml,
    build_numbering_xml, build_root_rels_xml, build_styles_xml, prepare_resources,
};

/// Ghi `IrDocument` thành file `.docx` trực tiếp tại `path` (dùng cho test & nội bộ).
pub fn write_docx_raw(
    doc: &IrDocument,
    path: &Path,
    profile: &WriteProfile,
) -> Result<(), DocxWriteError> {
    if let Err(violations) = doc.validate_invariants() {
        let detail = violations
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join("; ");
        return Err(DocxWriteError::InvalidIr { detail });
    }

    let res = prepare_resources(doc);

    let file = File::create(path)?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

    write_zip_part(
        &mut zip,
        "[Content_Types].xml",
        &build_content_types_xml(&res)?,
        opts,
    )?;
    write_zip_part(&mut zip, "_rels/.rels", &build_root_rels_xml()?, opts)?;
    write_zip_part(
        &mut zip,
        "docProps/core.xml",
        &build_core_props_xml(profile)?,
        opts,
    )?;
    write_zip_part(
        &mut zip,
        "word/_rels/document.xml.rels",
        &build_document_rels_xml(&res)?,
        opts,
    )?;
    write_zip_part(
        &mut zip,
        "word/styles.xml",
        &build_styles_xml(profile)?,
        opts,
    )?;
    write_zip_part(
        &mut zip,
        "word/numbering.xml",
        &build_numbering_xml(&doc.lists, &res)?,
        opts,
    )?;
    write_zip_part(
        &mut zip,
        "word/document.xml",
        &build_document_xml(doc, profile, &res)?,
        opts,
    )?;

    // Copy nguyên byte ảnh gốc (không nén lại làm giảm chất lượng - FR-4-N-05)
    for entry in res.media_by_asset.values() {
        let bytes = fs::read(&entry.bytes_path).map_err(|_| DocxWriteError::MissingAssetFile {
            asset_id: entry.asset_id.clone(),
            path: entry.bytes_path.clone(),
        })?;
        write_zip_part(&mut zip, &entry.zip_path, &bytes, stored)?;
    }

    zip.finish()?;
    Ok(())
}

/// Xuất file `.docx` nguyên tử kèm kiểm tra đọc lại (FR-4-E-03, FR-4-E-04, FR-4-E-06, EX-28).
///
/// - Chặn tuyệt đối ghi đè bất kỳ đường dẫn nào trong `protected_source_paths`.
/// - Nếu `desired_path` đã tồn tại → tự động tạo `Ten (2).docx`, `Ten (3).docx`...
/// - Ghi ra `.tmp_<uuid>.docx`, đọc lại bằng `docx_reader` đối chiếu số bảng/ảnh/ký tự, rồi `rename`.
pub fn export_docx_atomic(
    doc: &IrDocument,
    desired_path: &Path,
    profile: &WriteProfile,
    protected_source_paths: &[PathBuf],
) -> Result<PathBuf, DocxWriteError> {
    let dest_dir = desired_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| DocxWriteError::DestinationUnwritable {
            detail: "Không xác định được thư mục lưu".to_string(),
        })?;

    if !dest_dir.exists() {
        fs::create_dir_all(dest_dir).map_err(|e| DocxWriteError::DestinationUnwritable {
            detail: e.to_string(),
        })?;
    }

    // EX-28: Chặn tuyệt đối trùng với bất kỳ file nguồn nào
    if matches_any_protected(desired_path, protected_source_paths) {
        return Err(DocxWriteError::SourceOverwriteBlocked {
            path: desired_path.to_path_buf(),
        });
    }

    // FR-4-E-04: Không ghi đè file đã tồn tại
    let final_path = resolve_non_colliding_path(desired_path, protected_source_paths);

    // FR-4-E-03: Ghi file tạm cùng thư mục
    let tmp_path = dest_dir.join(format!(".tmp_{}.docx", Uuid::new_v4()));
    let write_res = write_docx_raw(doc, &tmp_path, profile);
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    // FR-4-E-06: Đọc lại file vừa ghi và đối chiếu cấu trúc
    let expected_stats = doc.stats();
    let readback = read_docx(&tmp_path);
    match readback {
        Ok(read_out) => {
            let actual_stats = read_out.doc.stats();
            if actual_stats.total_tables != expected_stats.total_tables
                || actual_stats.total_images != expected_stats.total_images
                || actual_stats.total_non_whitespace_chars
                    != expected_stats.total_non_whitespace_chars
            {
                let _ = fs::remove_file(&tmp_path);
                return Err(DocxWriteError::ReadbackMismatch {
                    detail: format!(
                        "Kỳ vọng (bảng={}, ảnh={}, ký tự={}) != thực tế (bảng={}, ảnh={}, ký tự={})",
                        expected_stats.total_tables,
                        expected_stats.total_images,
                        expected_stats.total_non_whitespace_chars,
                        actual_stats.total_tables,
                        actual_stats.total_images,
                        actual_stats.total_non_whitespace_chars
                    ),
                });
            }
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp_path);
            return Err(DocxWriteError::ReadbackMismatch {
                detail: e.to_string(),
            });
        }
    }

    // Đổi tên nguyên tử sang tên đích
    if let Err(e) = fs::rename(&tmp_path, &final_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(DocxWriteError::Io(e));
    }

    Ok(final_path)
}

fn write_zip_part(
    zip: &mut ZipWriter<File>,
    name: &str,
    data: &[u8],
    options: SimpleFileOptions,
) -> Result<(), DocxWriteError> {
    zip.start_file(name, options)?;
    zip.write_all(data)?;
    Ok(())
}

fn matches_any_protected(candidate: &Path, protected: &[PathBuf]) -> bool {
    let cand_norm = normalize_path_for_cmp(candidate);
    protected
        .iter()
        .any(|p| normalize_path_for_cmp(p) == cand_norm)
}

fn normalize_path_for_cmp(p: &Path) -> String {
    let resolved = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    resolved
        .to_string_lossy()
        .replace('/', "\\")
        .trim_start_matches("\\\\?\\")
        .to_ascii_lowercase()
}

pub fn resolve_non_colliding_path(desired: &Path, protected: &[PathBuf]) -> PathBuf {
    if !desired.exists() && !matches_any_protected(desired, protected) {
        return desired.to_path_buf();
    }
    let parent = desired.parent().unwrap_or_else(|| Path::new("."));
    let stem = desired
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Giao an ghep");
    let ext = desired
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("docx");

    for n in 2..=9_999u32 {
        let cand = parent.join(format!("{stem} ({n}).{ext}"));
        if !cand.exists() && !matches_any_protected(&cand, protected) {
            return cand;
        }
    }
    parent.join(format!("{stem} ({}).{ext}", Uuid::new_v4()))
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use std::collections::BTreeMap;

    use ir::{
        Align, Asset, Block, Cell, ImageBlock, Inline, IrDocument, ListDef, ListFormat, ListLevel,
        ListRef, Marks, ParaRole, Paragraph, Row, Table, VAlign, VMerge,
    };

    use super::*;

    fn minimal_png_bytes() -> Vec<u8> {
        // Ảnh PNG 1x1 hợp lệ
        vec![
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D,
            0xB0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ]
    }

    #[test]
    fn roundtrip_complex_document_and_atomic_export() {
        let dir = tempfile::tempdir().expect("tempdir");
        let img_path = dir.path().join("sample.png");
        fs::write(&img_path, minimal_png_bytes()).expect("write png");

        let mut assets = BTreeMap::new();
        assets.insert(
            "A1".to_string(),
            Asset {
                id: "A1".to_string(),
                mime: "image/png".to_string(),
                sha256: "deadbeef".to_string(),
                bytes_path: img_path.to_string_lossy().into_owned(),
                px_w: 1,
                px_h: 1,
            },
        );

        let mut lists = BTreeMap::new();
        lists.insert(
            "L1".to_string(),
            ListDef {
                id: "L1".to_string(),
                levels: vec![ListLevel {
                    format: ListFormat::Decimal,
                    bullet_char: None,
                    start: 1,
                }],
            },
        );

        let cell = |id: &str, text: &str, span: u32, vm: VMerge| Cell {
            id: id.to_string(),
            grid_span: span,
            v_merge: vm,
            v_align: VAlign::Top,
            shading: None,
            blocks: vec![Block::Paragraph(Paragraph {
                id: format!("{id}-p"),
                role: ParaRole::Normal,
                align: Align::Left,
                list: None,
                inlines: vec![Inline::Text {
                    text: text.to_string(),
                    marks: Marks::default(),
                }],
                origin: None,
            })],
        };

        let doc = IrDocument {
            blocks: vec![
                Block::Paragraph(Paragraph {
                    id: "B1".to_string(),
                    role: ParaRole::Title,
                    align: Align::Center,
                    list: None,
                    inlines: vec![Inline::Text {
                        text: "UNIT 5: /ˈæpl/ & <Lesson 1>".to_string(),
                        marks: Marks {
                            bold: true,
                            ..Marks::default()
                        },
                    }],
                    origin: None,
                }),
                Block::Paragraph(Paragraph {
                    id: "B2".to_string(),
                    role: ParaRole::Normal,
                    align: Align::Left,
                    list: Some(ListRef {
                        list_id: "L1".to_string(),
                        level: 0,
                    }),
                    inlines: vec![
                        Inline::Text {
                            text: "Warm-up ".to_string(),
                            marks: Marks {
                                italic: true,
                                ..Marks::default()
                            },
                        },
                        Inline::Link {
                            url: "https://example.com".to_string(),
                            children: vec![Inline::Text {
                                text: "Song".to_string(),
                                marks: Marks {
                                    underline: true,
                                    ..Marks::default()
                                },
                            }],
                        },
                    ],
                    origin: None,
                }),
                Block::Table(Table {
                    id: "T1".to_string(),
                    grid_cols: vec![2000, 4000, 4000],
                    header_rows: 1,
                    rows: vec![
                        Row {
                            id: "R0".to_string(),
                            cells: vec![
                                cell("C00", "Stages", 1, VMerge::None),
                                cell("C01", "Teacher", 1, VMerge::None),
                                cell("C02", "Students", 1, VMerge::None),
                            ],
                            cant_split: true,
                        },
                        Row {
                            id: "R1".to_string(),
                            cells: vec![
                                cell("C10", "Presentation", 1, VMerge::Restart),
                                cell("C11", "T shows picture", 1, VMerge::None),
                                cell("C12", "Ss listen", 1, VMerge::None),
                            ],
                            cant_split: false,
                        },
                        Row {
                            id: "R2".to_string(),
                            cells: vec![
                                cell("C20", "", 1, VMerge::Continue),
                                cell("C21", "T asks Ss to repeat", 2, VMerge::None),
                            ],
                            cant_split: false,
                        },
                    ],
                }),
                Block::Image(ImageBlock {
                    id: "B3".to_string(),
                    asset_id: "A1".to_string(),
                    width_emu: 914_400,
                    height_emu: 914_400,
                    alt: Some("Minh hoa".to_string()),
                }),
            ],
            assets,
            lists,
            ..IrDocument::default()
        };

        let out1 = dir.path().join("GiaoAn.docx");
        let saved1 =
            export_docx_atomic(&doc, &out1, &WriteProfile::default(), &[]).expect("export 1");
        assert_eq!(saved1, out1);

        // Xuất lần 2 cùng tên -> phải tạo "GiaoAn (2).docx" (FR-4-E-04 / AC-4.22)
        let saved2 =
            export_docx_atomic(&doc, &out1, &WriteProfile::default(), &[]).expect("export 2");
        assert_eq!(saved2, dir.path().join("GiaoAn (2).docx"));

        // Chặn ghi đè file nguồn (EX-28)
        let blocked = export_docx_atomic(
            &doc,
            &out1,
            &WriteProfile::default(),
            std::slice::from_ref(&out1),
        );
        assert!(matches!(
            blocked,
            Err(DocxWriteError::SourceOverwriteBlocked { .. })
        ));

        // Đọc lại và kiểm tra bảo toàn 100% văn bản, bảng, ảnh
        let read_back = read_docx(&saved1).expect("read back");
        assert_eq!(read_back.doc.stats().total_tables, 1);
        assert_eq!(read_back.doc.stats().total_images, 1);
        assert!(read_back.doc.plain_text().contains("/ˈæpl/ & <Lesson 1>"));
        assert!(read_back.doc.plain_text().contains("T asks Ss to repeat"));
    }
}
