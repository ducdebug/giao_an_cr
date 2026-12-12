use std::collections::BTreeMap;
use std::env;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use docx_reader::read_docx;
use docx_writer::{WriteProfile, export_docx_atomic, write_docx_raw};
use ir::{
    Align, Asset, Block, Cell, EquationBlock, EquationData, ImageBlock, Inline, IrDocument,
    ListDef, ListFormat, ListLevel, ListRef, Marks, ParaRole, Paragraph, Row, Table, VAlign,
    VMerge,
};
use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        print_usage();
        return ExitCode::FAILURE;
    }

    match args[1].as_str() {
        "inspect" => cmd_inspect(&args[2..]),
        "roundtrip" => cmd_roundtrip(&args[2..]),
        "gen-corpus" => cmd_gen_corpus(&args[2..]),
        _ => {
            print_usage();
            ExitCode::FAILURE
        }
    }
}

fn print_usage() {
    eprintln!("Sử dụng:");
    eprintln!("  cli inspect <file.docx> [--json <ir.json>]");
    eprintln!("  cli roundtrip <in.docx> <out.docx>");
    eprintln!("  cli gen-corpus <output_dir>");
}

fn cmd_inspect(args: &[String]) -> ExitCode {
    let Some(input) = args.first() else {
        eprintln!("Thiếu đường dẫn file đầu vào.");
        return ExitCode::FAILURE;
    };
    let json_out = args
        .windows(2)
        .find(|w| w[0] == "--json")
        .map(|w| PathBuf::from(&w[1]));

    match read_docx(Path::new(input)) {
        Ok(res) => {
            let stats = res.doc.stats();
            println!("=== Thống kê file: {input} ===");
            println!("SHA-256:            {}", res.sha256);
            println!("Số trang ước tính:  {}", res.estimated_pages);
            println!("Khối mức gốc:       {}", stats.top_level_blocks);
            println!("Đoạn văn:           {}", stats.total_paragraphs);
            println!("Bảng:               {}", stats.total_tables);
            println!("Hình ảnh:           {}", stats.total_images);
            println!("Công thức OMML:     {}", stats.total_equations);
            println!("Giữ chỗ:            {}", stats.total_placeholders);
            println!("Ký tự (không WS):   {}", stats.total_non_whitespace_chars);
            println!("Cảnh báo ({}):", res.warnings.len());
            for w in &res.warnings {
                println!("  - [{}] {}", w.code, w.message_vi);
            }

            if let Some(out_path) = json_out {
                match serde_json::to_string_pretty(&res.doc) {
                    Ok(json) => {
                        if let Err(e) = fs::write(&out_path, json) {
                            eprintln!("Không ghi được JSON: {e}");
                            return ExitCode::FAILURE;
                        }
                        println!("Đã xuất IR JSON tới: {}", out_path.display());
                    }
                    Err(e) => {
                        eprintln!("Lỗi tuần tự hóa IR: {e}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Lỗi đọc file [{}]: {}", e.code(), e.message_vi());
            ExitCode::FAILURE
        }
    }
}

fn cmd_roundtrip(args: &[String]) -> ExitCode {
    if args.len() < 2 {
        eprintln!("Cần đủ <in.docx> và <out.docx>.");
        return ExitCode::FAILURE;
    }
    let in_path = Path::new(&args[0]);
    let out_path = Path::new(&args[1]);

    let first = match read_docx(in_path) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("Lỗi đọc đầu vào [{}]: {}", e.code(), e.message_vi());
            return ExitCode::FAILURE;
        }
    };

    let saved = match export_docx_atomic(
        &first.doc,
        out_path,
        &WriteProfile::default(),
        &[in_path.to_path_buf()],
    ) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Lỗi ghi đầu ra [{}]: {}", e.code(), e.message_vi());
            return ExitCode::FAILURE;
        }
    };

    let second = match read_docx(&saved) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("Lỗi đọc lại file đã xuất: {e}");
            return ExitCode::FAILURE;
        }
    };

    let s1 = first.doc.stats();
    let s2 = second.doc.stats();

    println!(
        "Round-trip OK -> {} (bảng: {}=={}, ảnh: {}=={}, ký tự: {}=={})",
        saved.display(),
        s1.total_tables,
        s2.total_tables,
        s1.total_images,
        s2.total_images,
        s1.total_non_whitespace_chars,
        s2.total_non_whitespace_chars
    );

    if s1.total_tables != s2.total_tables
        || s1.total_images != s2.total_images
        || s1.total_non_whitespace_chars != s2.total_non_whitespace_chars
    {
        eprintln!("CẢNH BÁO: Sai lệch thống kê sau round-trip!");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

/// Sinh bộ fixture kiểm thử tự động trong `tests/corpus/` (Giai đoạn 0, SRS Mục 9.1).
fn cmd_gen_corpus(args: &[String]) -> ExitCode {
    let Some(dir_arg) = args.first() else {
        eprintln!("Thiếu thư mục đích cho gen-corpus.");
        return ExitCode::FAILURE;
    };
    let dir = Path::new(dir_arg);
    if let Err(e) = generate_test_corpus(dir) {
        eprintln!("Lỗi sinh test corpus: {e}");
        return ExitCode::FAILURE;
    }
    println!("Đã sinh bộ kiểm thử tự động tại: {}", dir.display());
    ExitCode::SUCCESS
}

fn generate_test_corpus(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let assets_tmp = dir.join("_assets_gen");
    fs::create_dir_all(&assets_tmp).map_err(|e| e.to_string())?;
    let png_path = assets_tmp.join("flashcard.png");
    fs::write(&png_path, minimal_png_bytes()).map_err(|e| e.to_string())?;

    let profile = WriteProfile::default();

    // 1. TC-D01: Bảng tiến trình 2 cột (Teacher / Students)
    let d01 = build_doc_two_col_table();
    write_docx_raw(&d01, &dir.join("TC_D01_table_2col.docx"), &profile)
        .map_err(|e| e.to_string())?;

    // 2. TC-D02 + TC-D03: Bảng 3 cột có gridSpan + vMerge
    let d03 = build_doc_three_col_vmerge();
    write_docx_raw(&d03, &dir.join("TC_D03_table_3col_vmerge.docx"), &profile)
        .map_err(|e| e.to_string())?;

    // 3. TC-D04: Ảnh độc lập & ảnh trong ô bảng
    let d04 = build_doc_with_images(&png_path);
    write_docx_raw(&d04, &dir.join("TC_D04_images.docx"), &profile).map_err(|e| e.to_string())?;

    // 4. TC-D05: Ký hiệu phiên âm IPA Unicode
    let d05 = build_doc_ipa();
    write_docx_raw(&d05, &dir.join("TC_D05_ipa.docx"), &profile).map_err(|e| e.to_string())?;

    // 5. TC-D06: File có đoạn font TCVN3 & VNI (viết XML trực tiếp để giữ w:rFonts)
    write_raw_xml_docx(
        &dir.join("TC_D06_legacy_tcvn3_vni.docx"),
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:rPr><w:rFonts w:ascii=".VnTime" w:hAnsi=".VnTime"/></w:rPr><w:t>Gi¸o ¸n tiÕng Anh líp 3</w:t></w:r></w:p>
    <w:p><w:r><w:rPr><w:rFonts w:ascii="VNI-Times" w:hAnsi="VNI-Times"/></w:rPr><w:t>Giaùo aùn tieáng Anh</w:t></w:r></w:p>
  </w:body>
</w:document>"#,
    )?;

    // 6. TC-D07: TextBox (DrawingML wps:txbx)
    write_raw_xml_docx(
        &dir.join("TC_D07_textbox.docx"),
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
  <w:body>
    <w:p><w:r><w:t>Before TextBox</w:t></w:r></w:p>
    <w:p><w:r><w:drawing><wps:txbx><w:txbxContent><w:p><w:r><w:t>Note inside TextBox: Unit 5 vocabulary</w:t></w:r></w:p></w:txbxContent></wps:txbx></w:drawing></w:r></w:p>
  </w:body>
</w:document>"#,
    )?;

    // 7. TC-D08: Công thức OMML
    let d08 = build_doc_omml();
    write_docx_raw(&d08, &dir.join("TC_D08_omml.docx"), &profile).map_err(|e| e.to_string())?;

    // 8. TC-D09: Danh sách nhiều cấp
    let d09 = build_doc_multilevel_list();
    write_docx_raw(&d09, &dir.join("TC_D09_lists.docx"), &profile).map_err(|e| e.to_string())?;

    // 9. TC-D11: Các file lỗi (EX-01, EX-03, EX-04, EX-11)
    let mut ole_doc = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    ole_doc.extend_from_slice(&[0u8; 64]);
    fs::write(dir.join("TC_D11_legacy.doc"), &ole_doc).map_err(|e| e.to_string())?;

    let mut ole_enc = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    ole_enc.extend_from_slice(b"E\0n\0c\0r\0y\0p\0t\0i\0o\0n\0I\0n\0f\0o");
    fs::write(dir.join("TC_D11_encrypted.docx"), &ole_enc).map_err(|e| e.to_string())?;

    fs::write(dir.join("TC_D11_corrupted.docx"), b"this is not a zip")
        .map_err(|e| e.to_string())?;

    write_docx_raw(
        &IrDocument::default(),
        &dir.join("TC_D11_empty.docx"),
        &profile,
    )
    .map_err(|e| e.to_string())?;

    let _ = fs::remove_dir_all(&assets_tmp);
    Ok(())
}

fn write_raw_xml_docx(path: &Path, doc_xml: &str) -> Result<(), String> {
    let f = File::create(path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipWriter::new(f);
    let opt = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    z.start_file("[Content_Types].xml", opt)
        .map_err(|e| e.to_string())?;
    z.write_all(
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#,
    )
    .map_err(|e| e.to_string())?;

    z.start_file("_rels/.rels", opt)
        .map_err(|e| e.to_string())?;
    z.write_all(
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#,
    )
    .map_err(|e| e.to_string())?;

    z.start_file("word/document.xml", opt)
        .map_err(|e| e.to_string())?;
    z.write_all(doc_xml.as_bytes()).map_err(|e| e.to_string())?;
    z.finish().map_err(|e| e.to_string())?;
    Ok(())
}

fn p(id: &str, role: ParaRole, text: &str, bold: bool) -> Block {
    Block::Paragraph(Paragraph {
        id: id.to_string(),
        role,
        align: Align::Left,
        list: None,
        inlines: vec![Inline::Text {
            text: text.to_string(),
            marks: Marks {
                bold,
                ..Marks::default()
            },
        }],
        origin: None,
    })
}

fn c(id: &str, text: &str, span: u32, vm: VMerge) -> Cell {
    Cell {
        id: id.to_string(),
        grid_span: span,
        v_merge: vm,
        v_align: VAlign::Top,
        shading: None,
        blocks: vec![p(&format!("{id}-p"), ParaRole::Normal, text, false)],
    }
}

fn build_doc_two_col_table() -> IrDocument {
    IrDocument {
        blocks: vec![
            p("B1", ParaRole::Title, "UNIT 5: MY HOBBIES - LESSON 1", true),
            p("B2", ParaRole::Heading1, "Warm-up (5')", true),
            Block::Table(Table {
                id: "T1".to_string(),
                grid_cols: vec![5000, 5000],
                header_rows: 1,
                rows: vec![
                    Row {
                        id: "R0".to_string(),
                        cells: vec![
                            c("C00", "Teacher's activities", 1, VMerge::None),
                            c("C01", "Students' activities", 1, VMerge::None),
                        ],
                        cant_split: true,
                    },
                    Row {
                        id: "R1".to_string(),
                        cells: vec![
                            c(
                                "C10",
                                "- T greets the class and plays Hello song.",
                                1,
                                VMerge::None,
                            ),
                            c("C11", "- Ss greet T and sing along.", 1, VMerge::None),
                        ],
                        cant_split: false,
                    },
                ],
            }),
        ],
        ..IrDocument::default()
    }
}

fn build_doc_three_col_vmerge() -> IrDocument {
    IrDocument {
        blocks: vec![
            p(
                "B1",
                ParaRole::Heading1,
                "Activity 1: Look, listen and repeat (10')",
                true,
            ),
            Block::Table(Table {
                id: "T1".to_string(),
                grid_cols: vec![2000, 4000, 4000],
                header_rows: 1,
                rows: vec![
                    Row {
                        id: "R0".to_string(),
                        cells: vec![
                            c("C00", "Stages/Time", 1, VMerge::None),
                            c("C01", "Teacher's activities", 1, VMerge::None),
                            c("C02", "Students' activities", 1, VMerge::None),
                        ],
                        cant_split: true,
                    },
                    Row {
                        id: "R1".to_string(),
                        cells: vec![
                            c("C10", "Presentation (10')", 1, VMerge::Restart),
                            c("C11", "- T introduces new vocabulary.", 1, VMerge::None),
                            c("C12", "- Ss listen carefully.", 1, VMerge::None),
                        ],
                        cant_split: false,
                    },
                    Row {
                        id: "R2".to_string(),
                        cells: vec![
                            c("C20", "", 1, VMerge::Continue),
                            c("C21", "- T models pronunciation twice.", 2, VMerge::None),
                        ],
                        cant_split: false,
                    },
                    Row {
                        id: "R3".to_string(),
                        cells: vec![
                            c("C30", "Wrap-up (5')", 1, VMerge::None),
                            c("C31", "- T summarizes the lesson.", 1, VMerge::None),
                            c("C32", "- Ss take notes.", 1, VMerge::None),
                        ],
                        cant_split: false,
                    },
                ],
            }),
        ],
        ..IrDocument::default()
    }
}

fn build_doc_with_images(png_path: &Path) -> IrDocument {
    let mut assets = BTreeMap::new();
    assets.insert(
        "A1".to_string(),
        Asset {
            id: "A1".to_string(),
            mime: "image/png".to_string(),
            sha256: "00112233".to_string(),
            bytes_path: png_path.to_string_lossy().into_owned(),
            px_w: 1,
            px_h: 1,
        },
    );
    IrDocument {
        blocks: vec![
            p("B1", ParaRole::Heading2, "Vocabulary Flashcards", true),
            Block::Image(ImageBlock {
                id: "B2".to_string(),
                asset_id: "A1".to_string(),
                width_emu: 1_828_800,
                height_emu: 1_828_800,
                alt: Some("Flashcard".to_string()),
            }),
            Block::Table(Table {
                id: "T1".to_string(),
                grid_cols: vec![5000, 5000],
                header_rows: 0,
                rows: vec![Row {
                    id: "R0".to_string(),
                    cells: vec![
                        c("C00", "Apple", 1, VMerge::None),
                        Cell {
                            id: "C01".to_string(),
                            grid_span: 1,
                            v_merge: VMerge::None,
                            v_align: VAlign::Center,
                            shading: None,
                            blocks: vec![Block::Image(ImageBlock {
                                id: "C01-img".to_string(),
                                asset_id: "A1".to_string(),
                                width_emu: 914_400,
                                height_emu: 914_400,
                                alt: None,
                            })],
                        },
                    ],
                    cant_split: false,
                }],
            }),
        ],
        assets,
        ..IrDocument::default()
    }
}

fn build_doc_ipa() -> IrDocument {
    IrDocument {
        blocks: vec![
            p("B1", ParaRole::Heading2, "Pronunciation Practice", true),
            p(
                "B2",
                ParaRole::Normal,
                "IPA check: /ˈæpl/ /θɪŋk/ /ʃiː/ /ðə/ /ʊ/ /ʒ/ /ŋ/",
                false,
            ),
        ],
        ..IrDocument::default()
    }
}

fn build_doc_omml() -> IrDocument {
    let omml = r#"<m:oMathPara><m:oMath><m:r><m:t>x+y=5</m:t></m:r></m:oMath></m:oMathPara>"#;
    let mut equations = BTreeMap::new();
    equations.insert(
        "EQ1".to_string(),
        EquationData {
            eq_id: "EQ1".to_string(),
            omml: omml.to_string(),
            linear_text: "x+y=5".to_string(),
        },
    );
    IrDocument {
        blocks: vec![
            p("B1", ParaRole::Normal, "Formula example:", false),
            Block::Equation(EquationBlock {
                id: "B2".to_string(),
                eq_id: "EQ1".to_string(),
                omml: omml.to_string(),
                linear_text: "x+y=5".to_string(),
            }),
        ],
        equations,
        ..IrDocument::default()
    }
}

fn build_doc_multilevel_list() -> IrDocument {
    let mut lists = BTreeMap::new();
    lists.insert(
        "L1".to_string(),
        ListDef {
            id: "L1".to_string(),
            levels: vec![
                ListLevel {
                    format: ListFormat::Decimal,
                    bullet_char: None,
                    start: 1,
                },
                ListLevel {
                    format: ListFormat::LowerLetter,
                    bullet_char: None,
                    start: 1,
                },
            ],
        },
    );
    IrDocument {
        blocks: vec![
            Block::Paragraph(Paragraph {
                id: "B1".to_string(),
                role: ParaRole::Normal,
                align: Align::Left,
                list: Some(ListRef {
                    list_id: "L1".to_string(),
                    level: 0,
                }),
                inlines: vec![Inline::Text {
                    text: "Objective one".to_string(),
                    marks: Marks::default(),
                }],
                origin: None,
            }),
            Block::Paragraph(Paragraph {
                id: "B2".to_string(),
                role: ParaRole::Normal,
                align: Align::Left,
                list: Some(ListRef {
                    list_id: "L1".to_string(),
                    level: 1,
                }),
                inlines: vec![Inline::Text {
                    text: "Sub-objective a".to_string(),
                    marks: Marks::default(),
                }],
                origin: None,
            }),
        ],
        lists,
        ..IrDocument::default()
    }
}

fn minimal_png_bytes() -> Vec<u8> {
    vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8,
        0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ]
}
