use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ai_gateway::{
    AiResponseStatus, IssueType, KeyringSecretStore, RetryPolicy, build_provider, run_ai_region_fix,
};
use chrono::{Local, Utc};
use composer::{
    ComposedDocument, EditRecord, Fragment, FragmentRange, SourceDoc, build_fragments_for_source,
    can_join_adjacent_tables, compose, extract_raw_fragment_blocks, hash_blocks,
    list_selectable_unit_ids,
};
use docx_reader::{ReadOptions, ReadWarning, preflight_check, read_docx_with_options};
use docx_writer::export_docx_atomic;
use ir::{Block, IrDocument, block_plain_text, section_heading_level};
use normalizer::{
    LocalFixKind, NormalizationProfile, QualityWarning, apply_local_fix as run_local_fix,
};
use serde::Serialize;
use session::{
    AppConfig, HistoryEntry, RecoverableSessionSummary, Session, validate_output_filename,
};
use tauri::State;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::state::{AppState, UiError, run_guarded};

const MAX_SOURCE_FILES: usize = 5;

#[derive(Debug, Clone, Serialize)]
pub struct SourceSummary {
    pub id: String,
    pub file_name: String,
    pub original_path: String,
    pub estimated_pages: u32,
    pub selected_fragment_count: usize,
    pub warnings: Vec<ReadWarning>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AddFilesResult {
    pub sources: Vec<SourceSummary>,
    pub errors: Vec<UiError>,
    pub limit_notice: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SourceDocumentView {
    pub id: String,
    pub file_name: String,
    pub ir: IrDocument,
    pub selected_unit_ids: Vec<String>,
    pub section_ranges: BTreeMap<String, Vec<String>>,
    pub warnings: Vec<ReadWarning>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FragmentView {
    pub id: String,
    pub source_id: String,
    pub source_name: String,
    pub block_ids: Vec<String>,
    pub include_table_header: bool,
    pub join_with_previous_table: bool,
    pub can_join_with_previous: bool,
    pub has_table: bool,
    pub has_edits: bool,
    pub preview_text: String,
    pub full_text: String,
    pub content_kind: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct OutputSpecView {
    pub output_name: String,
    pub output_dir: String,
    pub name_error: Option<String>,
    pub duplicate_warning: Option<String>,
    pub dir_writable: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PreviewResponse {
    pub doc: IrDocument,
    pub fragment_ranges: Vec<FragmentRange>,
    pub warnings: Vec<QualityWarning>,
    pub can_undo: bool,
    pub can_redo: bool,
    pub undo_description: Option<String>,
    pub redo_description: Option<String>,
    pub estimated_pages: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct FixResult {
    pub applied: bool,
    pub status: String,
    pub summary_vi: String,
    pub before_blocks: Vec<Block>,
    pub after_blocks: Vec<Block>,
    pub preview: PreviewResponse,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportResult {
    pub saved_path: String,
    pub saved_dir: String,
    pub auto_opened: bool,
    pub open_fallback_message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SettingsView {
    pub config: AppConfig,
    pub has_api_key: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AiAvailability {
    pub online: bool,
    pub has_api_key: bool,
    pub remaining_quota: u32,
    pub reason_vi: Option<String>,
}

/* ==================== PHIÊN LÀM VIỆC ==================== */

#[tauri::command]
pub fn check_recoverable_session(
    state: State<'_, AppState>,
) -> Result<Option<RecoverableSessionSummary>, UiError> {
    run_guarded(|| Ok(state.store.find_recoverable_session()))
}

#[tauri::command]
pub fn resume_session(state: State<'_, AppState>, session_id: String) -> Result<u8, UiError> {
    run_guarded(|| {
        let sess = state.store.load_session(&session_id).map_err(|_| {
            UiError::new(
                "EX-31",
                "Không mở lại được bài làm dở lần trước. Các file giáo án gốc của cô vẫn an toàn.",
            )
        })?;
        let step = sess.current_step.clamp(1, 4);
        let mut guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        *guard = Some(sess);
        Ok(step)
    })
}

#[tauri::command]
pub fn start_new_session(
    state: State<'_, AppState>,
    archive_previous: bool,
) -> Result<(), UiError> {
    run_guarded(|| {
        if archive_previous && let Some(prev) = state.store.find_recoverable_session() {
            let _ = state.store.archive_session(&prev.session_id);
        }
        let cfg = state
            .config
            .lock()
            .map_err(|_| UiError::internal())?
            .clone();
        let mut sess = Session::new(&cfg);
        let _ = state.store.save_session(&mut sess);
        let mut guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        *guard = Some(sess);
        Ok(())
    })
}

#[tauri::command]
pub fn set_current_step(state: State<'_, AppState>, step: u8) -> Result<(), UiError> {
    run_guarded(|| {
        let mut guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        if let Some(sess) = guard.as_mut() {
            sess.current_step = step.clamp(1, 4);
            let _ = state.store.save_session(sess);
        }
        Ok(())
    })
}

/* ==================== BƯỚC 1: CHỌN FILE ==================== */

#[tauri::command]
pub fn list_sources(state: State<'_, AppState>) -> Result<Vec<SourceSummary>, UiError> {
    run_guarded(|| {
        let guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        let Some(sess) = guard.as_ref() else {
            return Ok(Vec::new());
        };
        Ok(build_source_summaries(sess))
    })
}

#[tauri::command]
pub fn add_source_files(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<AddFilesResult, UiError> {
    run_guarded(|| {
        let mut guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        let sess = ensure_session(&mut guard, &state)?;

        let mut errors = Vec::new();
        let mut limit_notice = None;
        let mut last_dir: Option<String> = None;

        for raw_path in paths {
            if sess.sources.len() >= MAX_SOURCE_FILES {
                limit_notice = Some(
                    "Chỉ ghép được tối đa 5 file một lần. Đã nhận 5 file đầu tiên, các file còn lại chưa được thêm."
                        .to_string(),
                );
                break;
            }

            let path = PathBuf::from(&raw_path);
            if let Some(parent) = path.parent() {
                last_dir = Some(parent.to_string_lossy().into_owned());
            }

            let pre = match preflight_check(&path) {
                Ok(p) => p,
                Err(e) => {
                    errors.push(UiError::new(e.code(), e.message_vi()));
                    continue;
                }
            };

            // EX-06: Kiểm tra trùng file theo đường dẫn hoặc SHA-256
            if sess
                .sources
                .iter()
                .any(|s| s.sha256 == pre.sha256 || s.original_path.eq_ignore_ascii_case(&raw_path))
            {
                errors.push(UiError::new(
                    "EX-06",
                    format!("File '{}' đã có trong danh sách rồi.", pre.file_name),
                ));
                continue;
            }

            let next_num = next_source_number(&sess.sources);
            let source_id = format!("S{next_num}");

            // FR-1-09: Sao chép bản snapshot chỉ đọc ngay lập tức
            let (snapshot_path, sha256) = state
                .store
                .copy_source_snapshot(&sess.id, &source_id, &path)
                .map_err(|_| {
                    UiError::new(
                        "EX-09",
                        format!(
                            "Không đọc được file '{}'. Cô kiểm tra xem file có còn trên máy không nhé.",
                            pre.file_name
                        ),
                    )
                })?;

            // Parse ngay từ bản snapshot (không bao giờ đụng lại file gốc!)
            let read_opts = ReadOptions {
                id_prefix: format!("{source_id}-"),
                assets_dir: Some(state.store.session_assets_dir(&sess.id)),
            };
            let parsed = match read_docx_with_options(&snapshot_path, &read_opts) {
                Ok(r) => r,
                Err(e) => {
                    errors.push(UiError::new(e.code(), e.message_vi()));
                    continue;
                }
            };

            sess.sources.push(SourceDoc {
                id: source_id,
                file_name: pre.file_name,
                original_path: raw_path,
                sha256,
                snapshot_path: snapshot_path.to_string_lossy().into_owned(),
                estimated_pages: parsed.estimated_pages,
                ir: parsed.doc,
                warnings: parsed.warnings,
            });
        }

        let _ = state.store.save_session(sess);
        let summaries = build_source_summaries(sess);
        drop(guard);

        if let Some(dir) = last_dir
            && let Ok(mut cfg) = state.config.lock()
        {
            cfg.last_open_dir = dir;
            let _ = state.store.save_config(&cfg);
        }

        Ok(AddFilesResult {
            sources: summaries,
            errors,
            limit_notice,
        })
    })
}

#[tauri::command]
pub fn remove_source_file(
    state: State<'_, AppState>,
    source_id: String,
) -> Result<Vec<SourceSummary>, UiError> {
    run_guarded(|| {
        let mut guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        let sess = ensure_session(&mut guard, &state)?;
        sess.sources.retain(|s| s.id != source_id);
        sess.selections.remove(&source_id);
        sess.fragments.retain(|f| f.source_id != source_id);
        let _ = state.store.save_session(sess);
        Ok(build_source_summaries(sess))
    })
}

#[tauri::command]
pub fn reorder_source_file(
    state: State<'_, AppState>,
    from: usize,
    to: usize,
) -> Result<Vec<SourceSummary>, UiError> {
    run_guarded(|| {
        let mut guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        let sess = ensure_session(&mut guard, &state)?;
        if from < sess.sources.len() && to < sess.sources.len() && from != to {
            let item = sess.sources.remove(from);
            sess.sources.insert(to, item);
            let _ = state.store.save_session(sess);
        }
        Ok(build_source_summaries(sess))
    })
}

/* ==================== BƯỚC 2: CHỌN KHỐI ==================== */

#[tauri::command]
pub fn get_source_document(
    state: State<'_, AppState>,
    source_id: String,
) -> Result<SourceDocumentView, UiError> {
    run_guarded(|| {
        let guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        let sess = guard
            .as_ref()
            .ok_or_else(|| UiError::new("NO_SESSION", "Phiên làm việc chưa được khởi tạo."))?;
        let src = sess
            .sources
            .iter()
            .find(|s| s.id == source_id)
            .ok_or_else(|| UiError::new("NOT_FOUND", "Không tìm thấy file giáo án này."))?;

        let selected_unit_ids = sess.selections.get(&source_id).cloned().unwrap_or_default();
        let section_ranges = compute_section_ranges(&src.ir);

        Ok(SourceDocumentView {
            id: src.id.clone(),
            file_name: src.file_name.clone(),
            ir: src.ir.clone(),
            selected_unit_ids,
            section_ranges,
            warnings: src.warnings.clone(),
        })
    })
}

#[tauri::command]
pub fn set_file_selections(
    state: State<'_, AppState>,
    source_id: String,
    unit_ids: Vec<String>,
) -> Result<Vec<FragmentView>, UiError> {
    run_guarded(|| {
        let mut guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        let sess = ensure_session(&mut guard, &state)?;
        sess.selections.insert(source_id.clone(), unit_ids.clone());

        let Some(src) = sess.sources.iter().find(|s| s.id == source_id).cloned() else {
            return Ok(build_fragment_views(sess));
        };

        let existing_for_src: Vec<Fragment> = sess
            .fragments
            .iter()
            .filter(|f| f.source_id == source_id)
            .cloned()
            .collect();
        let new_for_src = build_fragments_for_source(
            &src,
            &unit_ids,
            &existing_for_src,
            &mut sess.next_fragment_seq,
        );

        // Giữ nguyên thứ tự mảnh của các file khác; thay thế nhóm mảnh của `source_id`
        let first_pos = sess.fragments.iter().position(|f| f.source_id == source_id);
        sess.fragments.retain(|f| f.source_id != source_id);
        if let Some(pos) = first_pos {
            for (offset, frag) in new_for_src.into_iter().enumerate() {
                sess.fragments.insert(pos + offset, frag);
            }
        } else {
            sess.fragments.extend(new_for_src);
        }

        // Tự động gợi ý nối bảng liền kề (mặc định bật theo FR-3-07)
        auto_detect_join_defaults(&mut sess.fragments, &sess.sources);

        let _ = state.store.save_session(sess);
        Ok(build_fragment_views(sess))
    })
}

/* ==================== BƯỚC 3: SẮP XẾP & ĐẶT TÊN ==================== */

#[tauri::command]
pub fn list_fragments(state: State<'_, AppState>) -> Result<Vec<FragmentView>, UiError> {
    run_guarded(|| {
        let guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        let Some(sess) = guard.as_ref() else {
            return Ok(Vec::new());
        };
        Ok(build_fragment_views(sess))
    })
}

#[tauri::command]
pub fn reorder_fragment(
    state: State<'_, AppState>,
    from: usize,
    to: usize,
) -> Result<Vec<FragmentView>, UiError> {
    run_guarded(|| {
        let mut guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        let sess = ensure_session(&mut guard, &state)?;
        if from < sess.fragments.len() && to < sess.fragments.len() && from != to {
            let item = sess.fragments.remove(from);
            sess.fragments.insert(to, item);
            auto_detect_join_defaults(&mut sess.fragments, &sess.sources);
            let _ = state.store.save_session(sess);
        }
        Ok(build_fragment_views(sess))
    })
}

#[tauri::command]
pub fn delete_fragment(
    state: State<'_, AppState>,
    fragment_id: String,
) -> Result<Vec<FragmentView>, UiError> {
    run_guarded(|| {
        let mut guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        let sess = ensure_session(&mut guard, &state)?;
        if let Some(idx) = sess.fragments.iter().position(|f| f.id == fragment_id) {
            let removed = sess.fragments.remove(idx);
            // Bỏ chọn các đơn vị tương ứng ở Bước 2 (FR-3-04)
            if let Some(sel) = sess.selections.get_mut(&removed.source_id) {
                sel.retain(|u| !removed.block_ids.contains(u));
            }
            sess.last_deleted_fragment = Some((idx, removed));
            let _ = state.store.save_session(sess);
        }
        Ok(build_fragment_views(sess))
    })
}

#[tauri::command]
pub fn undo_delete_fragment(state: State<'_, AppState>) -> Result<Vec<FragmentView>, UiError> {
    run_guarded(|| {
        let mut guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        let sess = ensure_session(&mut guard, &state)?;
        if let Some((idx, frag)) = sess.last_deleted_fragment.take() {
            let entry = sess.selections.entry(frag.source_id.clone()).or_default();
            for bid in &frag.block_ids {
                if !entry.contains(bid) {
                    entry.push(bid.clone());
                }
            }
            let pos = idx.min(sess.fragments.len());
            sess.fragments.insert(pos, frag);
            let _ = state.store.save_session(sess);
        }
        Ok(build_fragment_views(sess))
    })
}

#[tauri::command]
pub fn set_fragment_options(
    state: State<'_, AppState>,
    fragment_id: String,
    include_table_header: bool,
    join_with_previous_table: bool,
) -> Result<Vec<FragmentView>, UiError> {
    run_guarded(|| {
        let mut guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        let sess = ensure_session(&mut guard, &state)?;
        if let Some(frag) = sess.fragments.iter_mut().find(|f| f.id == fragment_id) {
            frag.include_table_header = include_table_header;
            frag.join_with_previous_table = join_with_previous_table;
            let _ = state.store.save_session(sess);
        }
        Ok(build_fragment_views(sess))
    })
}

#[tauri::command]
pub fn get_output_spec(state: State<'_, AppState>) -> Result<OutputSpecView, UiError> {
    run_guarded(|| {
        let mut guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        let sess = ensure_session(&mut guard, &state)?;
        Ok(build_output_spec_view(&sess.output_name, &sess.output_dir))
    })
}

#[tauri::command]
pub fn update_output_spec(
    state: State<'_, AppState>,
    name: String,
    dir: String,
) -> Result<OutputSpecView, UiError> {
    run_guarded(|| {
        let mut guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        let sess = ensure_session(&mut guard, &state)?;
        sess.output_name = name.clone();
        if !dir.trim().is_empty() {
            sess.output_dir = dir.clone();
        }
        let view = build_output_spec_view(&sess.output_name, &sess.output_dir);
        let _ = state.store.save_session(sess);
        drop(guard);

        if !dir.trim().is_empty()
            && view.dir_writable
            && let Ok(mut cfg) = state.config.lock()
        {
            cfg.default_output_dir = dir;
            let _ = state.store.save_config(&cfg);
        }

        Ok(view)
    })
}

/* ==================== BƯỚC 4: XEM TRƯỚC, SỬA LỖI & XUẤT ==================== */

#[tauri::command]
pub fn compose_preview(state: State<'_, AppState>) -> Result<PreviewResponse, UiError> {
    run_guarded(|| {
        let mut guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        let sess = ensure_session(&mut guard, &state)?;
        let cfg_profile = state
            .config
            .lock()
            .map_err(|_| UiError::internal())?
            .profile
            .clone();
        sess.profile = cfg_profile;
        build_preview_response(sess)
    })
}

#[tauri::command]
pub async fn check_ai_availability(state: State<'_, AppState>) -> Result<AiAvailability, UiError> {
    let (provider_kind, model, endpoint, remaining_quota) = {
        let mut cfg = state.config.lock().map_err(|_| UiError::internal())?;
        let rem = cfg.remaining_ai_quota();
        (
            cfg.ai_provider.clone(),
            cfg.ai_model.clone(),
            cfg.ai_endpoint.clone(),
            rem,
        )
    };

    let api_key = KeyringSecretStore::load_api_key();
    let has_api_key = api_key.is_some();

    if !has_api_key {
        return Ok(AiAvailability {
            online: true,
            has_api_key: false,
            remaining_quota,
            reason_vi: Some(
                "Chưa cài đặt khóa kết nối AI. Cô nhờ con vào mục ⚙ Cài đặt → Nâng cao để thiết lập nhé."
                    .to_string(),
            ),
        });
    }

    if remaining_quota == 0 {
        return Ok(AiAvailability {
            online: true,
            has_api_key: true,
            remaining_quota: 0,
            reason_vi: Some(
                "Hôm nay đã nhờ AI sửa nhiều lần rồi, ngày mai tính năng sẽ dùng lại được."
                    .to_string(),
            ),
        });
    }

    let provider = build_provider(&provider_kind, api_key.unwrap_or_default(), model, endpoint);
    match provider.health_check(Duration::from_secs(5)).await {
        Ok(()) => Ok(AiAvailability {
            online: true,
            has_api_key: true,
            remaining_quota,
            reason_vi: None,
        }),
        Err(ai_gateway::ProviderError::AuthOrQuota { .. }) => Ok(AiAvailability {
            online: true,
            has_api_key: true,
            remaining_quota,
            reason_vi: Some(
                "Tính năng nhờ AI sửa đang gặp trục trặc về tài khoản. Cô nhờ con kiểm tra giúp nhé."
                    .to_string(),
            ),
        }),
        Err(_) => Ok(AiAvailability {
            online: false,
            has_api_key: true,
            remaining_quota,
            reason_vi: Some(
                "Máy đang không có mạng nên tạm chưa nhờ AI sửa được. Các phần khác vẫn dùng bình thường."
                    .to_string(),
            ),
        }),
    }
}

#[tauri::command]
pub fn apply_local_fix(
    state: State<'_, AppState>,
    fragment_id: String,
    block_ids: Vec<String>,
    issue_types: Vec<String>,
) -> Result<FixResult, UiError> {
    run_guarded(|| {
        let mut guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        let sess = ensure_session(&mut guard, &state)?;

        let composed = compose(&sess.sources, &sess.fragments, &sess.profile)
            .map_err(|e| UiError::new("COMPOSE_ERR", e.to_string()))?;
        let (frag_idx, range) = locate_fragment_and_range(sess, &composed, &fragment_id)?;
        let (start_i, end_i) = resolve_region_bounds(&range.block_ids, &block_ids)?;

        let current_frag_blocks: Vec<Block> = range
            .block_ids
            .iter()
            .filter_map(|id| composed.doc.blocks.iter().find(|b| b.id() == id).cloned())
            .collect();
        let before_region = current_frag_blocks[start_i..=end_i].to_vec();
        let mut region = before_region.clone();
        let mut lists = sess.fragments[frag_idx].edited_lists.clone();
        for (k, v) in &composed.doc.lists {
            lists.insert(k.clone(), v.clone());
        }

        let mut changed = false;
        for it in &issue_types {
            let kind = match it.as_str() {
                "fragmented_lines" => Some(LocalFixKind::FragmentedLines),
                "messy_spacing" => Some(LocalFixKind::MessySpacing),
                "broken_list" => Some(LocalFixKind::BrokenList),
                _ => None,
            };
            if let Some(k) = kind
                && run_local_fix(&mut region, &mut lists, k)
            {
                changed = true;
            }
        }

        if !changed {
            let preview = build_preview_response(sess)?;
            return Ok(FixResult {
                applied: false,
                status: "no_change_needed".to_string(),
                summary_vi: "Bộ sửa nhanh không thấy lỗi quy tắc rõ rệt ở đoạn này. Cô có thể bấm 'Nhờ AI sửa' nếu cần."
                    .to_string(),
                before_blocks: before_region.clone(),
                after_blocks: before_region,
                preview,
            });
        }

        let mut updated_frag_blocks = Vec::new();
        updated_frag_blocks.extend_from_slice(&current_frag_blocks[..start_i]);
        updated_frag_blocks.extend(region.clone());
        updated_frag_blocks.extend_from_slice(&current_frag_blocks[end_i + 1..]);

        commit_fragment_edit(
            sess,
            &state.store,
            frag_idx,
            updated_frag_blocks,
            lists,
            "local_fix",
            issue_types,
            block_ids,
            "Đã sửa nhanh khoảng cách / ngắt dòng / danh sách.".to_string(),
        )?;

        let preview = build_preview_response(sess)?;
        Ok(FixResult {
            applied: true,
            status: "fixed".to_string(),
            summary_vi: "Đã sửa nhanh không cần mạng. Nếu chưa ưng, cô bấm Hoàn tác.".to_string(),
            before_blocks: before_region,
            after_blocks: region,
            preview,
        })
    })
}

#[tauri::command]
pub async fn request_ai_fix(
    state: State<'_, AppState>,
    fragment_id: String,
    block_ids: Vec<String>,
    issue_types: Vec<String>,
    user_note: String,
) -> Result<FixResult, UiError> {
    let api_key = KeyringSecretStore::load_api_key().ok_or_else(|| {
        UiError::new(
            "NO_API_KEY",
            "Chưa cài đặt khóa kết nối AI. Cô nhờ con vào mục ⚙ Cài đặt để thiết lập nhé.",
        )
    })?;

    let (provider_kind, model, endpoint, timeout_secs) = {
        let mut cfg = state.config.lock().map_err(|_| UiError::internal())?;
        if cfg.remaining_ai_quota() == 0 {
            return Err(UiError::new(
                "EX-25",
                "Hôm nay đã nhờ AI sửa nhiều lần rồi, ngày mai tính năng sẽ dùng lại được.",
            ));
        }
        (
            cfg.ai_provider.clone(),
            cfg.ai_model.clone(),
            cfg.ai_endpoint.clone(),
            cfg.ai_timeout_secs.clamp(15, 120),
        )
    };

    // Chuẩn bị snapshot dữ liệu mảnh trước khi gọi mạng (không giữ Mutex qua .await!)
    let (frag_blocks, start_i, end_i, assets, lists, equations, before_region) = {
        let guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        let sess = guard
            .as_ref()
            .ok_or_else(|| UiError::new("NO_SESSION", "Phiên làm việc chưa khởi tạo."))?;
        let composed = compose(&sess.sources, &sess.fragments, &sess.profile)
            .map_err(|e| UiError::new("COMPOSE_ERR", e.to_string()))?;
        let (_frag_idx, range) = locate_fragment_and_range(sess, &composed, &fragment_id)?;
        let (start_i, end_i) = resolve_region_bounds(&range.block_ids, &block_ids)?;
        let frag_blocks: Vec<Block> = range
            .block_ids
            .iter()
            .filter_map(|id| composed.doc.blocks.iter().find(|b| b.id() == id).cloned())
            .collect();
        let before_region = frag_blocks[start_i..=end_i].to_vec();
        (
            frag_blocks,
            start_i,
            end_i,
            composed.doc.assets,
            composed.doc.lists,
            composed.doc.equations,
            before_region,
        )
    };

    let parsed_issues: Vec<IssueType> = issue_types
        .iter()
        .map(|s| match s.as_str() {
            "broken_table" => IssueType::BrokenTable,
            "fragmented_lines" => IssueType::FragmentedLines,
            "broken_list" => IssueType::BrokenList,
            "messy_spacing" => IssueType::MessySpacing,
            "broken_textbox_or_equation" => IssueType::BrokenTextboxOrEquation,
            "garbled_font" => IssueType::GarbledFont,
            _ => IssueType::Other,
        })
        .collect();

    let cancel = CancellationToken::new();
    {
        let mut cguard = state.ai_cancel.lock().map_err(|_| UiError::internal())?;
        *cguard = Some(cancel.clone());
    }

    let provider = build_provider(&provider_kind, api_key, model, endpoint);
    let policy = RetryPolicy {
        timeout: Duration::from_secs(timeout_secs),
        ..RetryPolicy::default()
    };

    let ai_res = run_ai_region_fix(
        provider.as_ref(),
        &fragment_id,
        &frag_blocks,
        start_i,
        end_i,
        &assets,
        &lists,
        &equations,
        parsed_issues,
        user_note,
        &policy,
        cancel,
    )
    .await;

    if let Ok(mut cguard) = state.ai_cancel.lock() {
        *cguard = None;
    }

    let outcome = ai_res.map_err(|e| UiError::new(e.code(), e.message_vi()))?;

    // Tăng bộ đếm hạn mức AI trong ngày
    if let Ok(mut cfg) = state.config.lock() {
        cfg.increment_ai_usage();
        let _ = state.store.save_config(&cfg);
    }

    let mut guard = state
        .current_session
        .lock()
        .map_err(|_| UiError::internal())?;
    let sess = ensure_session(&mut guard, &state)?;

    if outcome.status != AiResponseStatus::Fixed {
        let preview = build_preview_response(sess)?;
        return Ok(FixResult {
            applied: false,
            status: format!("{:?}", outcome.status).to_lowercase(),
            summary_vi: outcome.summary_vi,
            before_blocks: before_region.clone(),
            after_blocks: before_region,
            preview,
        });
    }

    let frag_idx = sess
        .fragments
        .iter()
        .position(|f| f.id == fragment_id)
        .ok_or_else(|| UiError::new("NOT_FOUND", "Không tìm thấy phần cần sửa."))?;

    let after_end = outcome
        .updated_fragment_blocks
        .len()
        .saturating_sub(frag_blocks.len() - 1 - end_i);
    let after_region = outcome.updated_fragment_blocks[start_i..after_end].to_vec();

    commit_fragment_edit(
        sess,
        &state.store,
        frag_idx,
        outcome.updated_fragment_blocks,
        outcome.updated_lists,
        "ai_fix",
        issue_types,
        block_ids,
        outcome.summary_vi.clone(),
    )?;

    let preview = build_preview_response(sess)?;
    Ok(FixResult {
        applied: true,
        status: "fixed".to_string(),
        summary_vi: outcome.summary_vi,
        before_blocks: before_region,
        after_blocks: after_region,
        preview,
    })
}

#[tauri::command]
pub fn cancel_ai_fix(state: State<'_, AppState>) -> Result<(), UiError> {
    run_guarded(|| {
        if let Ok(guard) = state.ai_cancel.lock()
            && let Some(token) = guard.as_ref()
        {
            token.cancel();
        }
        Ok(())
    })
}

#[tauri::command]
pub fn revert_fragment(
    state: State<'_, AppState>,
    fragment_id: String,
) -> Result<PreviewResponse, UiError> {
    run_guarded(|| {
        let mut guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        let sess = ensure_session(&mut guard, &state)?;
        let frag_idx = sess
            .fragments
            .iter()
            .position(|f| f.id == fragment_id)
            .ok_or_else(|| UiError::new("NOT_FOUND", "Không tìm thấy phần này."))?;

        let entry = HistoryEntry {
            id: Uuid::new_v4().to_string(),
            fragment_id: fragment_id.clone(),
            description_vi: format!("Khôi phục phần {} về bản gốc mới ghép", frag_idx + 1),
            created_at: Utc::now().to_rfc3339(),
            before_blocks: sess.fragments[frag_idx].edited_blocks.clone(),
            before_lists: sess.fragments[frag_idx].edited_lists.clone(),
            after_blocks: None,
            after_lists: BTreeMap::new(),
        };

        sess.fragments[frag_idx].edited_blocks = None;
        sess.fragments[frag_idx].edited_lists.clear();
        sess.history.push(entry.clone());
        let _ = state.store.append_history_log(&sess.id, &entry);
        let _ = state.store.save_session(sess);

        build_preview_response(sess)
    })
}

#[tauri::command]
pub fn undo_edit(state: State<'_, AppState>) -> Result<PreviewResponse, UiError> {
    run_guarded(|| {
        let mut guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        let sess = ensure_session(&mut guard, &state)?;
        if let Some(entry) = sess.history.pop_undo()
            && let Some(frag) = sess
                .fragments
                .iter_mut()
                .find(|f| f.id == entry.fragment_id)
        {
            frag.edited_blocks = entry.before_blocks;
            frag.edited_lists = entry.before_lists;
            let _ = state.store.save_session(sess);
        }
        build_preview_response(sess)
    })
}

#[tauri::command]
pub fn redo_edit(state: State<'_, AppState>) -> Result<PreviewResponse, UiError> {
    run_guarded(|| {
        let mut guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        let sess = ensure_session(&mut guard, &state)?;
        if let Some(entry) = sess.history.pop_redo()
            && let Some(frag) = sess
                .fragments
                .iter_mut()
                .find(|f| f.id == entry.fragment_id)
        {
            frag.edited_blocks = entry.after_blocks;
            frag.edited_lists = entry.after_lists;
            let _ = state.store.save_session(sess);
        }
        build_preview_response(sess)
    })
}

#[tauri::command]
pub fn export_docx(state: State<'_, AppState>) -> Result<ExportResult, UiError> {
    run_guarded(|| {
        let mut guard = state
            .current_session
            .lock()
            .map_err(|_| UiError::internal())?;
        let sess = ensure_session(&mut guard, &state)?;

        let clean_name = validate_output_filename(&sess.output_name)
            .map_err(|msg| UiError::new("FR-3-09", msg))?;
        let dest_dir = PathBuf::from(&sess.output_dir);
        let desired_path = dest_dir.join(format!("{clean_name}.docx"));

        let protected_sources: Vec<PathBuf> = sess
            .sources
            .iter()
            .map(|s| PathBuf::from(&s.original_path))
            .collect();

        let composed = compose(&sess.sources, &sess.fragments, &sess.profile)
            .map_err(|e| UiError::new("COMPOSE_ERR", e.to_string()))?;

        let write_profile = sess.profile.to_write_profile(&clean_name);
        let saved_path = export_docx_atomic(
            &composed.doc,
            &desired_path,
            &write_profile,
            &protected_sources,
        )
        .map_err(|e| UiError::new(e.code(), e.message_vi()))?;

        sess.exported = true;
        let _ = state.store.save_session(sess);

        Ok(ExportResult {
            saved_path: saved_path.to_string_lossy().into_owned(),
            saved_dir: dest_dir.to_string_lossy().into_owned(),
            auto_opened: false,
            open_fallback_message: None,
        })
    })
}

/* ==================== CÀI ĐẶT ==================== */

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Result<SettingsView, UiError> {
    run_guarded(|| {
        let mut cfg = state.config.lock().map_err(|_| UiError::internal())?;
        cfg.refresh_daily_quota();
        Ok(SettingsView {
            config: cfg.clone(),
            has_api_key: KeyringSecretStore::has_api_key(),
        })
    })
}

#[tauri::command]
pub fn save_settings(
    state: State<'_, AppState>,
    config: AppConfig,
) -> Result<SettingsView, UiError> {
    run_guarded(|| {
        let mut cfg = state.config.lock().map_err(|_| UiError::internal())?;
        *cfg = config;
        state
            .store
            .save_config(&cfg)
            .map_err(|_| UiError::internal())?;
        let updated = cfg.clone();
        drop(cfg);

        if let Ok(mut sguard) = state.current_session.lock()
            && let Some(sess) = sguard.as_mut()
        {
            sess.profile = updated.profile.clone();
            let _ = state.store.save_session(sess);
        }

        Ok(SettingsView {
            config: updated,
            has_api_key: KeyringSecretStore::has_api_key(),
        })
    })
}

#[tauri::command]
pub fn reset_default_profile(state: State<'_, AppState>) -> Result<SettingsView, UiError> {
    run_guarded(|| {
        let mut cfg = state.config.lock().map_err(|_| UiError::internal())?;
        cfg.profile = NormalizationProfile::default();
        state
            .store
            .save_config(&cfg)
            .map_err(|_| UiError::internal())?;
        Ok(SettingsView {
            config: cfg.clone(),
            has_api_key: KeyringSecretStore::has_api_key(),
        })
    })
}

#[tauri::command]
pub fn set_api_key(state: State<'_, AppState>, api_key: String) -> Result<SettingsView, UiError> {
    run_guarded(|| {
        KeyringSecretStore::save_api_key(&api_key)
            .map_err(|msg| UiError::new("KEYRING_ERR", msg))?;
        let cfg = state
            .config
            .lock()
            .map_err(|_| UiError::internal())?
            .clone();
        Ok(SettingsView {
            config: cfg,
            has_api_key: KeyringSecretStore::has_api_key(),
        })
    })
}

#[tauri::command]
pub async fn test_ai_connection(state: State<'_, AppState>) -> Result<String, UiError> {
    let api_key = KeyringSecretStore::load_api_key().ok_or_else(|| {
        UiError::new(
            "NO_API_KEY",
            "Chưa nhập khóa API. Hãy nhập và bấm 'Lưu khóa' trước.",
        )
    })?;
    let (provider_kind, model, endpoint) = {
        let cfg = state.config.lock().map_err(|_| UiError::internal())?;
        (
            cfg.ai_provider.clone(),
            cfg.ai_model.clone(),
            cfg.ai_endpoint.clone(),
        )
    };
    let provider = build_provider(&provider_kind, api_key, model, endpoint);
    provider
        .health_check(Duration::from_secs(10))
        .await
        .map_err(|e| UiError::new("AI_TEST_FAIL", format!("Không kết nối được: {e}")))?;
    Ok("✓ Kết nối tới dịch vụ AI thành công!".to_string())
}

#[tauri::command]
pub fn export_debug_bundle(state: State<'_, AppState>) -> Result<String, UiError> {
    run_guarded(|| {
        let cfg = state
            .config
            .lock()
            .map_err(|_| UiError::internal())?
            .clone();
        let desktop = directories::UserDirs::new()
            .and_then(|u| u.desktop_dir().map(Path::to_path_buf))
            .unwrap_or_else(std::env::temp_dir);
        let stamp = Local::now().format("%Y%m%d-%H%M%S");
        let dest = desktop.join(format!("GhepGiaoAn-BaoLoi-{stamp}.zip"));
        state
            .store
            .export_debug_bundle(&dest, &cfg)
            .map_err(|_| UiError::internal())?;
        Ok(dest.to_string_lossy().into_owned())
    })
}

/* ==================== HELPER NỘI BỘ ==================== */

fn ensure_session<'a>(
    guard: &'a mut Option<Session>,
    state: &AppState,
) -> Result<&'a mut Session, UiError> {
    if guard.is_none() {
        let cfg = state
            .config
            .lock()
            .map_err(|_| UiError::internal())?
            .clone();
        *guard = Some(Session::new(&cfg));
    }
    guard.as_mut().ok_or_else(UiError::internal)
}

fn next_source_number(sources: &[SourceDoc]) -> usize {
    sources
        .iter()
        .filter_map(|s| s.id.strip_prefix('S').and_then(|n| n.parse::<usize>().ok()))
        .max()
        .unwrap_or(0)
        + 1
}

fn build_source_summaries(sess: &Session) -> Vec<SourceSummary> {
    sess.sources
        .iter()
        .map(|s| {
            let count = sess
                .fragments
                .iter()
                .filter(|f| f.source_id == s.id)
                .count();
            SourceSummary {
                id: s.id.clone(),
                file_name: s.file_name.clone(),
                original_path: s.original_path.clone(),
                estimated_pages: s.estimated_pages,
                selected_fragment_count: count,
                warnings: s.warnings.clone(),
            }
        })
        .collect()
}

/// Tính danh sách unit IDs thuộc mỗi tiêu đề mục cho nút "Chọn cả mục này" (FR-2-11).
fn compute_section_ranges(doc: &IrDocument) -> BTreeMap<String, Vec<String>> {
    let mut ranges = BTreeMap::new();
    let all_units = list_selectable_unit_ids(doc);

    // Ánh xạ block index → phạm vi vị trí trong `all_units`
    let mut block_unit_spans: Vec<(usize, usize)> = Vec::with_capacity(doc.blocks.len());
    let mut cursor = 0usize;
    for block in &doc.blocks {
        let count = match block {
            Block::Table(t) => ir::compute_atomic_row_groups(t).len(),
            _ => 1,
        };
        block_unit_spans.push((cursor, cursor + count));
        cursor += count;
    }

    for (idx, block) in doc.blocks.iter().enumerate() {
        if let Block::Paragraph(p) = block
            && let Some(level) = section_heading_level(p)
        {
            let mut end_block = idx + 1;
            while end_block < doc.blocks.len() {
                if let Block::Paragraph(next_p) = &doc.blocks[end_block]
                    && let Some(next_lvl) = section_heading_level(next_p)
                    && next_lvl <= level
                {
                    break;
                }
                end_block += 1;
            }
            let u_start = block_unit_spans[idx].0;
            let u_end = block_unit_spans[end_block - 1].1;
            if u_end > u_start {
                ranges.insert(p.id.clone(), all_units[u_start..u_end].to_vec());
            }
        }
    }
    ranges
}

fn auto_detect_join_defaults(fragments: &mut [Fragment], sources: &[SourceDoc]) {
    for i in 0..fragments.len() {
        if i == 0 {
            fragments[i].join_with_previous_table = false;
        } else {
            let can_join = can_join_adjacent_tables(&fragments[i - 1], &fragments[i], sources);
            if !can_join {
                fragments[i].join_with_previous_table = false;
            }
        }
    }
}

fn build_fragment_views(sess: &Session) -> Vec<FragmentView> {
    sess.fragments
        .iter()
        .enumerate()
        .map(|(idx, f)| {
            let can_join =
                idx > 0 && can_join_adjacent_tables(&sess.fragments[idx - 1], f, &sess.sources);
            let has_table = f.block_ids.iter().any(|u| u.contains(":G"));
            let full_text = extract_raw_fragment_blocks(f, &sess.sources)
                .map(|bs| {
                    bs.iter()
                        .map(block_plain_text)
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_else(|_| f.preview_text.clone());

            FragmentView {
                id: f.id.clone(),
                source_id: f.source_id.clone(),
                source_name: f.source_name.clone(),
                block_ids: f.block_ids.clone(),
                include_table_header: f.include_table_header,
                join_with_previous_table: f.join_with_previous_table && can_join,
                can_join_with_previous: can_join,
                has_table,
                has_edits: f.edited_blocks.is_some(),
                preview_text: f.preview_text.clone(),
                full_text,
                content_kind: f.content_kind.clone(),
            }
        })
        .collect()
}

fn build_output_spec_view(name: &str, dir: &str) -> OutputSpecView {
    let name_res = validate_output_filename(name);
    let (clean_name, name_error) = match name_res {
        Ok(c) => (Some(c), None),
        Err(e) => (None, Some(e)),
    };

    let dir_path = PathBuf::from(dir);
    let dir_writable = if dir_path.exists() {
        dir_path.is_dir()
    } else {
        fs::create_dir_all(&dir_path).is_ok()
    };

    let duplicate_warning = if let Some(cn) = clean_name {
        let candidate = dir_path.join(format!("{cn}.docx"));
        if candidate.exists() {
            Some(format!(
                "Đã có file cùng tên ở đây. Khi xuất, máy sẽ tự đặt tên mới là '{cn} (2).docx' để không ghi đè."
            ))
        } else {
            None
        }
    } else {
        None
    };

    OutputSpecView {
        output_name: name.to_string(),
        output_dir: dir.to_string(),
        name_error,
        duplicate_warning,
        dir_writable,
    }
}

fn build_preview_response(sess: &Session) -> Result<PreviewResponse, UiError> {
    let composed = compose(&sess.sources, &sess.fragments, &sess.profile)
        .map_err(|e| UiError::new("COMPOSE_ERR", e.to_string()))?;
    let stats = composed.doc.stats();
    let estimated_pages = ((stats.total_non_whitespace_chars / 2200) as u32).max(1);
    Ok(PreviewResponse {
        doc: composed.doc,
        fragment_ranges: composed.fragment_ranges,
        warnings: composed.warnings,
        can_undo: sess.history.can_undo(),
        can_redo: sess.history.can_redo(),
        undo_description: sess
            .history
            .undo_stack
            .last()
            .map(|e| e.description_vi.clone()),
        redo_description: sess
            .history
            .redo_stack
            .last()
            .map(|e| e.description_vi.clone()),
        estimated_pages,
    })
}

fn locate_fragment_and_range<'a>(
    sess: &Session,
    composed: &'a ComposedDocument,
    fragment_id: &str,
) -> Result<(usize, &'a FragmentRange), UiError> {
    let frag_idx = sess
        .fragments
        .iter()
        .position(|f| f.id == fragment_id)
        .ok_or_else(|| UiError::new("NOT_FOUND", "Không tìm thấy phần cần sửa."))?;
    let range = composed
        .fragment_ranges
        .iter()
        .find(|r| r.fragment_id == fragment_id)
        .ok_or_else(|| {
            UiError::new(
                "NOT_FOUND",
                "Không xác định được vị trí phần trong bản xem trước.",
            )
        })?;
    Ok((frag_idx, range))
}

fn resolve_region_bounds(
    frag_block_ids: &[String],
    selected_block_ids: &[String],
) -> Result<(usize, usize), UiError> {
    let idx_map: HashMap<&str, usize> = frag_block_ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();
    let mut min_i = usize::MAX;
    let mut max_i = 0usize;
    let mut found = false;
    for sid in selected_block_ids {
        if let Some(&i) = idx_map.get(sid.as_str()) {
            min_i = min_i.min(i);
            max_i = max_i.max(i);
            found = true;
        }
    }
    if !found {
        return Err(UiError::new(
            "EMPTY_REGION",
            "Cô hãy bấm chọn ít nhất một đoạn trên trang giáo án trước nhé.",
        ));
    }
    Ok((min_i, max_i))
}

#[allow(clippy::too_many_arguments)]
fn commit_fragment_edit(
    sess: &mut Session,
    store: &session::SessionStore,
    frag_idx: usize,
    updated_blocks: Vec<Block>,
    updated_lists: BTreeMap<String, ir::ListDef>,
    kind: &str,
    issue_types: Vec<String>,
    region_block_ids: Vec<String>,
    summary_vi: String,
) -> Result<(), UiError> {
    let before_blocks = sess.fragments[frag_idx].edited_blocks.clone();
    let before_lists = sess.fragments[frag_idx].edited_lists.clone();
    let before_hash = before_blocks
        .as_deref()
        .map(hash_blocks)
        .unwrap_or_default();
    let after_hash = hash_blocks(&updated_blocks);

    let now = Utc::now().to_rfc3339();
    let frag_id = sess.fragments[frag_idx].id.clone();
    let entry = HistoryEntry {
        id: Uuid::new_v4().to_string(),
        fragment_id: frag_id.clone(),
        description_vi: format!("{} (Phần {})", summary_vi, frag_idx + 1),
        created_at: now.clone(),
        before_blocks,
        before_lists,
        after_blocks: Some(updated_blocks.clone()),
        after_lists: updated_lists.clone(),
    };

    sess.fragments[frag_idx].edited_blocks = Some(updated_blocks);
    sess.fragments[frag_idx].edited_lists = updated_lists;
    let edit_num = sess.fragments[frag_idx].edits.len() + 1;
    sess.fragments[frag_idx].edits.push(EditRecord {
        edit_id: format!("E{edit_num}"),
        kind: kind.to_string(),
        issue_types,
        region_block_ids,
        before_hash,
        after_hash,
        created_at: now,
        summary_vi,
    });

    sess.history.push(entry.clone());
    let _ = store.append_history_log(&sess.id, &entry);
    let _ = store.save_session(sess);
    Ok(())
}
