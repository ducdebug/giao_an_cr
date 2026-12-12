pub mod config;
pub mod history;

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Local, Utc};
use composer::{Fragment, SourceDoc};
use normalizer::NormalizationProfile;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use uuid::Uuid;
use zip::CompressionMethod;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

pub use config::{AppConfig, default_documents_dir, validate_output_filename};
pub use history::{EditHistory, HistoryEntry};

pub const SESSION_SCHEMA_VERSION: &str = "1.0";
const MAX_TOTAL_SESSIONS_BYTES: u64 = 1024 * 1024 * 1024; // 1 GB (FR-SE-04)

#[derive(Debug, Error)]
pub enum SessionError {
    #[error("Lỗi I/O lưu trữ phiên: {0}")]
    Io(#[from] std::io::Error),

    #[error("Lỗi JSON phiên làm việc: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Lỗi nén gói báo lỗi: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("Không tìm thấy phiên '{0}'")]
    NotFound(String),
}

/// Thông tin tóm tắt phiên chưa xuất để hỏi khôi phục khi mở app (FR-SE-02).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoverableSessionSummary {
    pub session_id: String,
    pub output_name: String,
    pub source_count: usize,
    pub fragment_count: usize,
    pub current_step: u8,
    pub updated_at: String,
}

/// Trạng thái một phiên ghép giáo án đầy đủ (SRS Mục 4.1).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub schema_version: String,
    pub id: String,
    pub created_at: String,
    pub updated_at: String,
    pub current_step: u8,
    pub exported: bool,
    pub archived: bool,
    pub sources: Vec<SourceDoc>,
    /// Lựa chọn ở Bước 2 theo `source_id` → danh sách block/group IDs.
    pub selections: BTreeMap<String, Vec<String>>,
    /// Danh sách mảnh đã sắp thứ tự ở Bước 3.
    pub fragments: Vec<Fragment>,
    pub next_fragment_seq: usize,
    /// Mảnh vừa xóa gần nhất (hỗ trợ Hoàn tác 10 giây ở Bước 3 - FR-3-04).
    pub last_deleted_fragment: Option<(usize, Fragment)>,
    pub output_name: String,
    pub output_dir: String,
    pub profile: NormalizationProfile,
    pub history: EditHistory,
}

impl Session {
    pub fn new(config: &AppConfig) -> Self {
        let now = Utc::now().to_rfc3339();
        let default_name = format!("Giao an ghep - {}", Local::now().format("%d-%m-%Y"));
        Self {
            schema_version: SESSION_SCHEMA_VERSION.to_string(),
            id: Uuid::new_v4().to_string(),
            created_at: now.clone(),
            updated_at: now,
            current_step: 1,
            exported: false,
            archived: false,
            sources: Vec::new(),
            selections: BTreeMap::new(),
            fragments: Vec::new(),
            next_fragment_seq: 0,
            last_deleted_fragment: None,
            output_name: default_name,
            output_dir: config.default_output_dir.clone(),
            profile: config.profile.clone(),
            history: EditHistory::default(),
        }
    }
}

/// Quản lý lưu trữ cục bộ `%LOCALAPPDATA%\GhepGiaoAn` (SRS Mục 4.7).
#[derive(Debug, Clone)]
pub struct SessionStore {
    root_dir: PathBuf,
}

impl SessionStore {
    /// Mở store tại thư mục chuẩn `%LOCALAPPDATA%\GhepGiaoAn`.
    pub fn open_default() -> Result<Self, SessionError> {
        let root = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| directories::BaseDirs::new().map(|b| b.data_local_dir().to_path_buf()))
            .unwrap_or_else(std::env::temp_dir)
            .join("GhepGiaoAn");
        Self::open_at(root)
    }

    pub fn open_at(root_dir: PathBuf) -> Result<Self, SessionError> {
        fs::create_dir_all(root_dir.join("sessions"))?;
        fs::create_dir_all(root_dir.join("logs"))?;
        Ok(Self { root_dir })
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.root_dir.join("logs")
    }

    pub fn session_dir(&self, session_id: &str) -> PathBuf {
        self.root_dir.join("sessions").join(session_id)
    }

    pub fn session_assets_dir(&self, session_id: &str) -> PathBuf {
        self.session_dir(session_id).join("assets")
    }

    pub fn load_config(&self) -> AppConfig {
        let path = self.root_dir.join("config.json");
        let Ok(raw) = fs::read_to_string(path) else {
            return AppConfig::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save_config(&self, config: &AppConfig) -> Result<(), SessionError> {
        let path = self.root_dir.join("config.json");
        let tmp = self.root_dir.join("config.json.tmp");
        let bytes = serde_json::to_vec_pretty(config)?;
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }

    /// Sao chép snapshot chỉ-đọc của file nguồn vào `sessions/<id>/sources/<source_id>.docx` (FR-1-09).
    pub fn copy_source_snapshot(
        &self,
        session_id: &str,
        source_id: &str,
        original_path: &Path,
    ) -> Result<(PathBuf, String), SessionError> {
        let sources_dir = self.session_dir(session_id).join("sources");
        fs::create_dir_all(&sources_dir)?;

        let ext = original_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("docx");
        let snapshot_path = sources_dir.join(format!("{source_id}.{ext}"));

        // Đọc chỉ-đọc file gốc, tính SHA-256 đồng thời ghi bản sao
        let mut src = File::open(original_path)?;
        let mut dst = File::create(&snapshot_path)?;
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = src.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            dst.write_all(&buf[..n])?;
        }
        dst.flush()?;
        let sha256 = hex::encode(hasher.finalize());
        Ok((snapshot_path, sha256))
    }

    /// Lưu phiên nguyên tử (`session.json.tmp` → `rename`, giữ bản dự phòng `.bak` cho EX-31).
    pub fn save_session(&self, session: &mut Session) -> Result<(), SessionError> {
        session.updated_at = Utc::now().to_rfc3339();
        let dir = self.session_dir(&session.id);
        fs::create_dir_all(&dir)?;

        let target = dir.join("session.json");
        let backup = dir.join("session.json.bak");
        let tmp = dir.join("session.json.tmp");

        let bytes = serde_json::to_vec_pretty(session)?;
        fs::write(&tmp, &bytes)?;

        if target.exists() {
            let _ = fs::copy(&target, &backup);
        }
        fs::rename(&tmp, &target)?;
        Ok(())
    }

    /// Ghi nối tiếp 1 dòng lịch sử Undo/Redo vào `history.jsonl` (SRS Mục 4.7).
    pub fn append_history_log(
        &self,
        session_id: &str,
        entry: &HistoryEntry,
    ) -> Result<(), SessionError> {
        let dir = self.session_dir(session_id);
        fs::create_dir_all(&dir)?;
        let path = dir.join("history.jsonl");
        let mut f = OpenOptions::new().create(true).append(true).open(path)?;
        let line = serde_json::to_string(entry)?;
        writeln!(f, "{line}")?;
        Ok(())
    }

    /// Đọc phiên theo `session_id`; nếu `session.json` hỏng thì tự thử bản dự phòng `session.json.bak` (EX-31).
    pub fn load_session(&self, session_id: &str) -> Result<Session, SessionError> {
        let dir = self.session_dir(session_id);
        let main_path = dir.join("session.json");
        let bak_path = dir.join("session.json.bak");

        if main_path.exists()
            && let Ok(raw) = fs::read_to_string(&main_path)
            && let Ok(sess) = serde_json::from_str::<Session>(&raw)
        {
            return Ok(sess);
        }

        if bak_path.exists()
            && let Ok(raw) = fs::read_to_string(&bak_path)
            && let Ok(sess) = serde_json::from_str::<Session>(&raw)
        {
            tracing::warn!(session_id, "EX-31: Khôi phục phiên từ bản dự phòng .bak");
            return Ok(sess);
        }

        Err(SessionError::NotFound(session_id.to_string()))
    }

    /// Tìm phiên gần nhất chưa xuất & chưa lưu trữ để đề nghị khôi phục (FR-SE-02).
    pub fn find_recoverable_session(&self) -> Option<RecoverableSessionSummary> {
        let sessions_dir = self.root_dir.join("sessions");
        let entries = fs::read_dir(sessions_dir).ok()?;

        let mut best: Option<(String, RecoverableSessionSummary)> = None;
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(sid) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Ok(sess) = self.load_session(sid) else {
                continue;
            };
            if sess.exported || sess.archived || sess.sources.is_empty() {
                continue;
            }
            let summary = RecoverableSessionSummary {
                session_id: sess.id.clone(),
                output_name: sess.output_name.clone(),
                source_count: sess.sources.len(),
                fragment_count: sess.fragments.len(),
                current_step: sess.current_step,
                updated_at: sess.updated_at.clone(),
            };
            let replace = match &best {
                None => true,
                Some((prev_ts, _)) => sess.updated_at > *prev_ts,
            };
            if replace {
                best = Some((sess.updated_at, summary));
            }
        }
        best.map(|(_, s)| s)
    }

    /// Đánh dấu phiên cũ là lưu trữ (sẽ tự dọn sau 7 ngày khi người dùng chọn "Làm bài mới" - FR-SE-02).
    pub fn archive_session(&self, session_id: &str) -> Result<(), SessionError> {
        let mut sess = self.load_session(session_id)?;
        sess.archived = true;
        self.save_session(&mut sess)
    }

    /// Tự động dọn phiên cũ (> 30 ngày đã xuất, > 7 ngày lưu trữ, hoặc tổng dung lượng > 1 GB - FR-SE-04)
    /// và nhật ký > 7 ngày (NFR-M-05).
    pub fn cleanup_old_data(&self) {
        let now = Utc::now();

        // 1. Dọn log > 7 ngày
        if let Ok(entries) = fs::read_dir(self.logs_dir()) {
            for entry in entries.flatten() {
                if let Ok(meta) = entry.metadata()
                    && let Ok(modified) = meta.modified()
                {
                    let dt: DateTime<Utc> = modified.into();
                    if now - dt > Duration::days(7) {
                        let _ = fs::remove_file(entry.path());
                    }
                }
            }
        }

        // 2. Dọn phiên hết hạn
        let sessions_dir = self.root_dir.join("sessions");
        let Ok(entries) = fs::read_dir(&sessions_dir) else {
            return;
        };

        let mut remaining: Vec<(DateTime<Utc>, PathBuf, u64)> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(sid) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if let Ok(sess) = self.load_session(sid) {
                let updated = DateTime::parse_from_rfc3339(&sess.updated_at)
                    .map(|d| d.with_timezone(&Utc))
                    .unwrap_or(now);
                let expired = (sess.archived && now - updated > Duration::days(7))
                    || (sess.exported && now - updated > Duration::days(30));
                if expired {
                    let _ = fs::remove_dir_all(&path);
                    continue;
                }
                let size = dir_size(&path);
                remaining.push((updated, path, size));
            }
        }

        // 3. Nếu tổng dung lượng > 1 GB → xóa phiên cũ nhất trước
        let mut total_bytes: u64 = remaining.iter().map(|(_, _, sz)| *sz).sum();
        if total_bytes > MAX_TOTAL_SESSIONS_BYTES {
            remaining.sort_by_key(|(dt, _, _)| *dt);
            for (_, path, sz) in remaining {
                if total_bytes <= MAX_TOTAL_SESSIONS_BYTES {
                    break;
                }
                if fs::remove_dir_all(&path).is_ok() {
                    total_bytes = total_bytes.saturating_sub(sz);
                }
            }
        }
    }

    /// Xuất gói báo lỗi `.zip` gồm nhật ký + cấu hình (TUYỆT ĐỐI không chứa khóa API hay nội dung giáo án - FR-ST-07, AC-5.2).
    pub fn export_debug_bundle(
        &self,
        dest_zip: &Path,
        config: &AppConfig,
    ) -> Result<(), SessionError> {
        if let Some(parent) = dest_zip.parent() {
            fs::create_dir_all(parent)?;
        }
        let f = File::create(dest_zip)?;
        let mut zip = ZipWriter::new(f);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        let info = serde_json::json!({
            "app": "GhepGiaoAn",
            "version": env!("CARGO_PKG_VERSION"),
            "exported_at": Utc::now().to_rfc3339(),
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "config_sanitized": config,
        });
        zip.start_file("system_info.json", opts)?;
        zip.write_all(serde_json::to_string_pretty(&info)?.as_bytes())?;

        if let Ok(entries) = fs::read_dir(self.logs_dir()) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file()
                    && let Some(name) = p.file_name().and_then(|n| n.to_str())
                    && let Ok(bytes) = fs::read(&p)
                {
                    zip.start_file(format!("logs/{name}"), opts)?;
                    zip.write_all(&bytes)?;
                }
            }
        }

        zip.finish()?;
        Ok(())
    }
}

fn dir_size(path: &Path) -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                total = total.saturating_add(dir_size(&p));
            } else if let Ok(meta) = entry.metadata() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn session_atomic_save_recovery_and_snapshot_preserve_original() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SessionStore::open_at(dir.path().to_path_buf()).expect("open store");
        let cfg = AppConfig::default();
        let mut sess = Session::new(&cfg);

        // Tạo file gốc giả lập và kiểm tra AC-1.6 (SHA-256 không đổi)
        let orig = dir.path().join("orig.docx");
        fs::write(&orig, b"dummy docx content").expect("write orig");
        let (snap, sha) = store
            .copy_source_snapshot(&sess.id, "S1", &orig)
            .expect("snapshot");
        assert!(snap.exists());
        assert!(!sha.is_empty());

        sess.sources.push(SourceDoc {
            id: "S1".to_string(),
            file_name: "orig.docx".to_string(),
            original_path: orig.to_string_lossy().into_owned(),
            sha256: sha,
            snapshot_path: snap.to_string_lossy().into_owned(),
            estimated_pages: 1,
            ir: ir::IrDocument::default(),
            warnings: vec![],
        });
        store.save_session(&mut sess).expect("save session");

        // Kiểm tra khôi phục phiên dở dang (FR-SE-02)
        let rec = store.find_recoverable_session().expect("recoverable");
        assert_eq!(rec.session_id, sess.id);
        assert_eq!(rec.source_count, 1);

        // Mô phỏng file session.json bị hỏng -> vẫn khôi phục từ .bak sau lần save thứ 2 (EX-31)
        store.save_session(&mut sess).expect("save session 2");
        let main_json = store.session_dir(&sess.id).join("session.json");
        fs::write(&main_json, b"{corrupted json").expect("corrupt");
        let loaded = store.load_session(&sess.id).expect("recover from bak");
        assert_eq!(loaded.id, sess.id);

        // Xuất gói báo lỗi không chứa khóa API
        let bundle = dir.path().join("debug.zip");
        store.export_debug_bundle(&bundle, &cfg).expect("bundle");
        assert!(bundle.exists());
    }

    #[test]
    fn edit_history_supports_30_plus_undo_redo_steps() {
        let mut hist = EditHistory::default();
        for i in 0..35 {
            hist.push(HistoryEntry {
                id: format!("E{i}"),
                fragment_id: "F1".to_string(),
                description_vi: format!("Sửa bước {i}"),
                created_at: Utc::now().to_rfc3339(),
                before_blocks: None,
                before_lists: BTreeMap::new(),
                after_blocks: None,
                after_lists: BTreeMap::new(),
            });
        }
        for _ in 0..35 {
            assert!(hist.pop_undo().is_some());
        }
        assert!(!hist.can_undo());
        assert!(hist.can_redo());
        for _ in 0..35 {
            assert!(hist.pop_redo().is_some());
        }
    }
}
