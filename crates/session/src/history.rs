use std::collections::BTreeMap;

use ir::{Block, ListDef, ListId};
use serde::{Deserialize, Serialize};

pub const MIN_HISTORY_CAPACITY: usize = 50;

/// Một mục lịch sử Undo/Redo ở Bước 4 (lưu chính xác trước/sau của mảnh bị sửa - FR-4-U-02/03).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: String,
    pub fragment_id: String,
    pub description_vi: String,
    pub created_at: String,
    pub before_blocks: Option<Vec<Block>>,
    pub before_lists: BTreeMap<ListId, ListDef>,
    pub after_blocks: Option<Vec<Block>>,
    pub after_lists: BTreeMap<ListId, ListDef>,
}

/// Ngăn xếp Undo/Redo lưu ≥ 30 bước (mặc định giữ 50 bước).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EditHistory {
    pub undo_stack: Vec<HistoryEntry>,
    pub redo_stack: Vec<HistoryEntry>,
}

impl EditHistory {
    pub fn push(&mut self, entry: HistoryEntry) {
        self.undo_stack.push(entry);
        self.redo_stack.clear();
        if self.undo_stack.len() > MIN_HISTORY_CAPACITY {
            let excess = self.undo_stack.len() - MIN_HISTORY_CAPACITY;
            self.undo_stack.drain(..excess);
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn pop_undo(&mut self) -> Option<HistoryEntry> {
        let entry = self.undo_stack.pop()?;
        self.redo_stack.push(entry.clone());
        Some(entry)
    }

    pub fn pop_redo(&mut self) -> Option<HistoryEntry> {
        let entry = self.redo_stack.pop()?;
        self.undo_stack.push(entry.clone());
        Some(entry)
    }
}
