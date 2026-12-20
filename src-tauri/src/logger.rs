use serde::Serialize;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

const MAX_LOG_ENTRIES: usize = 300;

fn now_unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub id: u64,
    pub ts: u64,
    /// "info" | "success" | "warn" | "error"
    pub level: String,
    /// "forwarder" | "login" | "proxy" | "mail" | "system"
    pub category: String,
    pub message: String,
}

pub struct AppLogger {
    app: AppHandle,
    entries: Mutex<VecDeque<LogEntry>>,
    seq: AtomicU64,
}

impl AppLogger {
    pub fn new(app: AppHandle) -> Arc<Self> {
        Arc::new(Self {
            app,
            entries: Mutex::new(VecDeque::with_capacity(MAX_LOG_ENTRIES)),
            seq: AtomicU64::new(1),
        })
    }

    pub fn log(&self, level: &str, category: &str, message: impl Into<String>) {
        let entry = LogEntry {
            id: self.seq.fetch_add(1, Ordering::Relaxed),
            ts: now_unix_millis(),
            level: level.to_string(),
            category: category.to_string(),
            message: message.into(),
        };
        if let Ok(mut buf) = self.entries.lock() {
            if buf.len() >= MAX_LOG_ENTRIES {
                buf.pop_front();
            }
            buf.push_back(entry.clone());
        }
        let _ = self.app.emit("app-log", entry);
    }

    pub fn info(&self, category: &str, message: impl Into<String>) {
        self.log("info", category, message);
    }

    #[allow(dead_code)]
    pub fn success(&self, category: &str, message: impl Into<String>) {
        self.log("success", category, message);
    }

    #[allow(dead_code)]
    pub fn warn(&self, category: &str, message: impl Into<String>) {
        self.log("warn", category, message);
    }

    #[allow(dead_code)]
    pub fn error(&self, category: &str, message: impl Into<String>) {
        self.log("error", category, message);
    }

    pub fn snapshot(&self) -> Vec<LogEntry> {
        self.entries
            .lock()
            .map(|buf| buf.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn clear(&self) {
        if let Ok(mut buf) = self.entries.lock() {
            buf.clear();
        }
        let _ = self.app.emit("app-logs-cleared", ());
    }
}
