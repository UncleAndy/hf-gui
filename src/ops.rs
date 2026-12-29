//! Shared operations layer for long-running and one-shot CLI actions.
//!
//! Downloads keep their specialized queue in `downloads.rs`; this module
//! provides the common `Operation`/`OperationManager` skeleton for uploads,
//! sync, logs, endpoint/job actions and other background commands.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Kind of a background operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpKind {
    Download,
    Upload,
    UploadLargeFolder,
    Sync,
    SpaceLogs,
    JobLogs,
    Command,
}

/// Lifecycle status of an operation.
#[derive(Debug, Clone, PartialEq)]
pub enum OpStatus {
    Queued,
    Running,
    Paused,
    Completed,
    Failed(String),
    Cancelled,
}

impl OpStatus {
    /// Terminal states no longer occupy an active slot.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            OpStatus::Completed | OpStatus::Failed(_) | OpStatus::Cancelled
        )
    }
}

/// A single background operation with progress, log tail and cancel flag.
#[derive(Debug, Clone)]
pub struct Operation {
    pub id: String,
    pub kind: OpKind,
    pub title: String,
    pub status: OpStatus,
    pub progress: Option<f64>,
    pub log_tail: Vec<String>,
    pub cancel_flag: Arc<AtomicBool>,
}

impl Operation {
    pub fn new(id: impl Into<String>, kind: OpKind, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            kind,
            title: title.into(),
            status: OpStatus::Queued,
            progress: None,
            log_tail: Vec::new(),
            cancel_flag: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Request cancellation; workers poll this flag.
    pub fn request_cancel(&self) {
        self.cancel_flag.store(true, Ordering::SeqCst);
    }

    /// Whether cancellation has been requested.
    pub fn is_cancel_requested(&self) -> bool {
        self.cancel_flag.load(Ordering::SeqCst)
    }

    /// Append a log line, keeping at most `max_lines` in the tail.
    pub fn push_log(&mut self, line: impl Into<String>, max_lines: usize) {
        self.log_tail.push(line.into());
        if max_lines > 0 && self.log_tail.len() > max_lines {
            let extra = self.log_tail.len() - max_lines;
            self.log_tail.drain(0..extra);
        }
    }
}

/// Queue/history container for operations with bounded terminal history.
#[derive(Debug)]
pub struct OperationManager {
    ops: Vec<Operation>,
    next_id: u64,
    history_limit: usize,
    max_log_lines: usize,
}

impl Default for OperationManager {
    fn default() -> Self {
        Self::new()
    }
}

impl OperationManager {
    pub fn new() -> Self {
        Self {
            ops: Vec::new(),
            next_id: 0,
            history_limit: 50,
            max_log_lines: 200,
        }
    }

    /// Create a new queued operation and return its id.
    pub fn add(&mut self, kind: OpKind, title: impl Into<String>) -> String {
        self.next_id += 1;
        let id = format!("op-{}", self.next_id);
        self.ops.push(Operation::new(id.clone(), kind, title));
        id
    }

    pub fn len(&self) -> usize {
        self.ops.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    pub fn active_count(&self) -> usize {
        self.ops
            .iter()
            .filter(|op| !op.status.is_terminal())
            .count()
    }

    pub fn list(&self) -> &[Operation] {
        &self.ops
    }

    pub fn get(&self, id: &str) -> Option<&Operation> {
        self.ops.iter().find(|op| op.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Operation> {
        self.ops.iter_mut().find(|op| op.id == id)
    }

    pub fn request_cancel(&mut self, id: &str) -> bool {
        if let Some(op) = self.get_mut(id) {
            op.request_cancel();
            if !op.status.is_terminal() {
                op.status = OpStatus::Cancelled;
            }
            true
        } else {
            false
        }
    }

    pub fn set_status(&mut self, id: &str, status: OpStatus) -> bool {
        if let Some(op) = self.get_mut(id) {
            op.status = status;
            if op.status.is_terminal() {
                op.progress = None;
            }
            true
        } else {
            false
        }
    }

    pub fn set_progress(&mut self, id: &str, progress: Option<f64>) -> bool {
        if let Some(op) = self.get_mut(id) {
            op.progress = progress;
            true
        } else {
            false
        }
    }

    pub fn push_log(&mut self, id: &str, line: impl Into<String>) -> bool {
        let max = self.max_log_lines;
        if let Some(op) = self.get_mut(id) {
            op.push_log(line, max);
            true
        } else {
            false
        }
    }

    /// Drop the oldest terminal operations beyond the history limit.
    pub fn prune_terminal(&mut self) -> usize {
        let mut terminal: Vec<usize> = self
            .ops
            .iter()
            .enumerate()
            .filter(|(_, op)| op.status.is_terminal())
            .map(|(i, _)| i)
            .collect();
        let mut removed = 0;
        while terminal.len() > self.history_limit {
            let idx = terminal.remove(0);
            if idx < self.ops.len() {
                self.ops.remove(idx);
                terminal = terminal
                    .into_iter()
                    .map(|i| if i > idx { i - 1 } else { i })
                    .collect();
                removed += 1;
            }
        }
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operation_lifecycle_and_cancel_flag() {
        let mut mgr = OperationManager::new();
        let id = mgr.add(OpKind::Sync, "sync local->bucket");
        assert_eq!(mgr.active_count(), 1);
        assert_eq!(mgr.get(&id).unwrap().status, OpStatus::Queued);

        assert!(mgr.set_status(&id, OpStatus::Running));
        assert!(mgr.set_progress(&id, Some(0.5)));
        assert!(mgr.push_log(&id, "line 1"));
        assert!(mgr.request_cancel(&id));
        let op = mgr.get(&id).unwrap();
        assert!(op.is_cancel_requested());
        assert_eq!(op.status, OpStatus::Cancelled);
        assert_eq!(mgr.active_count(), 0);
        assert!(!mgr.request_cancel("missing"));
    }

    #[test]
    fn log_tail_is_bounded_and_history_pruned() {
        let mut mgr = OperationManager::new();
        mgr.history_limit = 2;
        mgr.max_log_lines = 3;
        let id = mgr.add(OpKind::Command, "cmd");
        for i in 0..10 {
            mgr.push_log(&id, format!("l{i}"));
        }
        let op = mgr.get(&id).unwrap();
        assert_eq!(op.log_tail, vec!["l7", "l8", "l9"]);

        for i in 0..4 {
            let id = mgr.add(OpKind::Sync, format!("s{i}"));
            mgr.set_status(&id, OpStatus::Completed);
        }
        let removed = mgr.prune_terminal();
        assert_eq!(removed, 2);
        assert_eq!(mgr.len(), 3);
    }
}
