pub mod commands;
pub mod state;

use std::fs::OpenOptions;

use chrono::Local;
use tauri::Manager;
use tracing_subscriber::EnvFilter;

use crate::state::AppState;

fn init_logging(logs_dir: &std::path::Path) {
    let _ = std::fs::create_dir_all(logs_dir);
    let log_file = logs_dir.join(format!("app-{}.log", Local::now().format("%Y-%m-%d")));
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    if let Ok(file) = OpenOptions::new().create(true).append(true).open(log_file) {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_ansi(false)
            .with_writer(std::sync::Mutex::new(file))
            .try_init();
    } else {
        let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app_state = match AppState::initialize() {
        Ok(st) => {
            init_logging(&st.store.logs_dir());
            st
        }
        Err(e) => {
            eprintln!("Không khởi tạo được thư mục dữ liệu ứng dụng: {e}");
            return;
        }
    };

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // FR-G-08: Đưa cửa sổ đang mở lên phía trước nếu mở lần 2
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.show();
                let _ = win.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            commands::check_recoverable_session,
            commands::resume_session,
            commands::start_new_session,
            commands::set_current_step,
            commands::list_sources,
            commands::add_source_files,
            commands::remove_source_file,
            commands::reorder_source_file,
            commands::get_source_document,
            commands::set_file_selections,
            commands::list_fragments,
            commands::reorder_fragment,
            commands::delete_fragment,
            commands::undo_delete_fragment,
            commands::set_fragment_options,
            commands::get_output_spec,
            commands::update_output_spec,
            commands::compose_preview,
            commands::check_ai_availability,
            commands::apply_local_fix,
            commands::request_ai_fix,
            commands::cancel_ai_fix,
            commands::revert_fragment,
            commands::undo_edit,
            commands::redo_edit,
            commands::export_docx,
            commands::get_settings,
            commands::save_settings,
            commands::reset_default_profile,
            commands::set_api_key,
            commands::test_ai_connection,
            commands::export_debug_bundle,
        ]);

    if let Err(e) = builder.run(tauri::generate_context!()) {
        tracing::error!(error = %e, "Lỗi chạy ứng dụng Tauri");
    }
}
