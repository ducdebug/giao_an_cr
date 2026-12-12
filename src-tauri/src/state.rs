use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use session::{AppConfig, Session, SessionStore};
use tokio_util::sync::CancellationToken;

/// Lỗi trả ra giao diện WebView — 100% tiếng Việt, không bao giờ lộ lỗi Rust thô (NFR-R-04).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiError {
    pub code: String,
    pub message_vi: String,
}

impl UiError {
    pub fn new(code: impl Into<String>, message_vi: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message_vi: message_vi.into(),
        }
    }

    pub fn internal() -> Self {
        Self::new(
            "MSG-07",
            "Có trục trặc nhỏ. Bài của cô vẫn được giữ an toàn. Cô thử lại, nếu vẫn bị thì nhờ con xem giúp (bấm 'Xuất gói báo lỗi').",
        )
    }
}

/// Trạng thái toàn cục của ứng dụng Tauri.
pub struct AppState {
    pub store: SessionStore,
    pub current_session: Mutex<Option<Session>>,
    pub config: Mutex<AppConfig>,
    pub ai_cancel: Mutex<Option<CancellationToken>>,
}

impl AppState {
    pub fn initialize() -> Result<Self, String> {
        let store = SessionStore::open_default().map_err(|e| e.to_string())?;
        store.cleanup_old_data();
        let config = store.load_config();
        Ok(Self {
            store,
            current_session: Mutex::new(None),
            config: Mutex::new(config),
            ai_cancel: Mutex::new(None),
        })
    }
}

/// Bọc mọi logic lệnh Tauri trong `std::panic::catch_unwind` để đảm bảo không bao giờ sập ứng dụng (NFR-R-04).
pub fn run_guarded<T, F>(f: F) -> Result<T, UiError>
where
    F: FnOnce() -> Result<T, UiError>,
{
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(res) => res,
        Err(_) => {
            tracing::error!("Bắt được panic tại biên lệnh Tauri — đã chặn sập ứng dụng");
            Err(UiError::internal())
        }
    }
}
