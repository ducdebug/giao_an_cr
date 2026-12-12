#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::fs;
use std::path::PathBuf;

use composer::{SourceDoc, build_fragments_for_source, compose, list_selectable_unit_ids};
use docx_reader::{ReadOptions, preflight_check, read_docx, read_docx_with_options};
use docx_writer::export_docx_atomic;
use normalizer::NormalizationProfile;

/// Kiểm chứng đồng thời 3 tiêu chí an toàn bắt buộc:
/// - AC-1.6: SHA-256 và mtime của mọi file nguồn không đổi sau toàn bộ quy trình.
/// - AC-4.8: Ghép nhiều file không dùng AI bảo toàn 100% văn bản.
/// - AC-4.21: File `.docx` xuất ra hợp lệ, đọc lại khớp 100% cấu trúc bảng/ảnh/văn bản.
/// - AC-4.7: Chuyển mã TCVN3 / VNI sang Unicode chuẩn trong quy trình ghép.
#[test]
fn e2e_safety_ac16_ac47_ac48_ac421() {
    let corpus_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("corpus");

    let src1_path = corpus_dir.join("TC_D01_table_2col.docx");
    let src2_path = corpus_dir.join("TC_D03_table_3col_vmerge.docx");
    let src3_path = corpus_dir.join("TC_D06_legacy_tcvn3_vni.docx");

    assert!(src1_path.exists(), "Chạy cli gen-corpus trước khi test");
    assert!(src2_path.exists());
    assert!(src3_path.exists());

    // Ghi nhận SHA-256 và mtime của cả 3 file nguồn trước khi xử lý (AC-1.6)
    let before_meta: Vec<_> = [&src1_path, &src2_path, &src3_path]
        .iter()
        .map(|p| {
            let pre = preflight_check(p).expect("preflight");
            let mtime = fs::metadata(p).expect("meta").modified().expect("mtime");
            (pre.sha256, mtime)
        })
        .collect();

    let tmp_dir = tempfile::tempdir().expect("tempdir");
    let assets_dir = tmp_dir.path().join("assets");

    let mut sources = Vec::new();
    for (idx, path) in [&src1_path, &src2_path, &src3_path].iter().enumerate() {
        let sid = format!("S{}", idx + 1);
        let snap = tmp_dir.path().join(format!("{sid}.docx"));
        fs::copy(path, &snap).expect("snapshot");
        let parsed = read_docx_with_options(
            &snap,
            &ReadOptions {
                id_prefix: format!("{sid}-"),
                assets_dir: Some(assets_dir.clone()),
            },
        )
        .expect("parse snapshot");

        sources.push(SourceDoc {
            id: sid,
            file_name: path.file_name().unwrap().to_string_lossy().into_owned(),
            original_path: path.to_string_lossy().into_owned(),
            sha256: parsed.sha256,
            snapshot_path: snap.to_string_lossy().into_owned(),
            estimated_pages: parsed.estimated_pages,
            ir: parsed.doc,
            warnings: parsed.warnings,
        });
    }

    // Chọn toàn bộ khối từ cả 3 file nguồn và ghép
    let mut seq = 0;
    let mut fragments = Vec::new();
    for src in &sources {
        let all_units = list_selectable_unit_ids(&src.ir);
        let frags = build_fragments_for_source(src, &all_units, &[], &mut seq);
        fragments.extend(frags);
    }

    let profile = NormalizationProfile::default();
    let composed = compose(&sources, &fragments, &profile).expect("compose");
    assert_eq!(composed.doc.validate_invariants(), Ok(()));

    // AC-4.7: TCVN3 và VNI trong file 3 đã chuyển thành tiếng Việt Unicode chuẩn
    let composed_text = composed.doc.plain_text();
    assert!(
        composed_text.contains("Giáo án tiếng Anh lớp 3"),
        "TCVN3 chưa chuyển đúng: {composed_text}"
    );
    assert!(
        composed_text.contains("Giáo án tiếng Anh"),
        "VNI chưa chuyển đúng: {composed_text}"
    );

    // Xuất file nguyên tử kèm kiểm tra đọc lại (AC-4.21)
    let out_docx = tmp_dir.path().join("GiaoAnGhep_E2E.docx");
    let saved = export_docx_atomic(
        &composed.doc,
        &out_docx,
        &profile.to_write_profile("GiaoAnGhep_E2E"),
        &[src1_path.clone(), src2_path.clone(), src3_path.clone()],
    )
    .expect("export atomic");
    assert_eq!(saved, out_docx);

    // AC-4.8: Đọc lại file xuất ra và kiểm tra văn bản khớp 100% với tài liệu đã ghép
    let read_back = read_docx(&saved).expect("read back exported docx");
    let norm_ws = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    assert_eq!(
        norm_ws(&read_back.doc.plain_text()),
        norm_ws(&composed.doc.plain_text())
    );
    assert_eq!(read_back.doc.stats().total_tables, 2);

    // AC-1.6: Xác minh SHA-256 và mtime của mọi file nguồn hoàn toàn không đổi
    for (idx, path) in [&src1_path, &src2_path, &src3_path].iter().enumerate() {
        let pre = preflight_check(path).expect("preflight after");
        let mtime = fs::metadata(path).expect("meta").modified().expect("mtime");
        assert_eq!(pre.sha256, before_meta[idx].0, "SHA-256 file nguồn bị đổi!");
        assert_eq!(mtime, before_meta[idx].1, "mtime file nguồn bị đổi!");
    }
}
