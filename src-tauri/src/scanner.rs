use crate::chrome::{resolve_chrome_exe, spawn_custom_profile, spawn_standard_profile};
use crate::store::{ag_status_key, AgStatusRecord, StoreState};
use crate::uia_scanner::spawn_uia_watcher;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

pub const DEFAULT_RECEIVER_PORT: u16 = 47823;
const JOB_TIMEOUT_SECS: u64 = 28;

static JOB_SEQ: AtomicU64 = AtomicU64::new(1);

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    out
}

pub fn build_appeal_url(
    authuser: Option<u32>,
    email: &str,
    job_id: Option<&str>,
    auto_appeal: bool,
) -> String {
    let mut params = Vec::new();
    if let Some(idx) = authuser {
        params.push(format!("authuser={idx}"));
    } else if !email.trim().is_empty() {
        params.push(format!("authuser={}", percent_encode_query(email.trim())));
    }
    if let Some(jid) = job_id {
        if !jid.trim().is_empty() {
            params.push(format!("cb_job={}", percent_encode_query(jid.trim())));
            params.push(format!("cb_appeal={}", if auto_appeal { "1" } else { "0" }));
        }
    }
    if params.is_empty() {
        "https://antigravity.google.com/appeal".to_string()
    } else {
        format!("https://antigravity.google.com/appeal?{}", params.join("&"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanTarget {
    pub directory: String,
    pub profile_name: String,
    #[serde(default)]
    pub raw_profile_name: String,
    pub email: String,
    pub authuser: Option<u32>,
    #[serde(default)]
    pub custom_user_data_dir: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveScanJob {
    pub job_id: String,
    pub directory: String,
    pub profile_name: String,
    pub raw_profile_name: String,
    pub email: String,
    pub authuser: Option<u32>,
    pub auto_appeal: bool,
    pub started_at: u64,
    pub custom_user_data_dir: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanQueueSnapshot {
    pub running: bool,
    pub server_port: u16,
    pub concurrency: usize,
    pub auto_appeal: bool,
    pub total: usize,
    pub completed: usize,
    pub active_jobs: Vec<ActiveScanJob>,
    pub queued_count: usize,
    pub active_found: usize,
    pub suspended_found: usize,
    pub appealed_found: usize,
    pub manual_found: usize,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExtensionReportPayload {
    #[serde(default)]
    job_id: Option<String>,
    #[serde(default)]
    status: String,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    authuser: Option<u32>,
    #[serde(default)]
    appealed: bool,
}

#[derive(Default)]
struct QueueInner {
    running: bool,
    concurrency: usize,
    auto_appeal: bool,
    total: usize,
    completed: usize,
    active_found: usize,
    suspended_found: usize,
    appealed_found: usize,
    manual_found: usize,
    pending: VecDeque<ScanTarget>,
    active_jobs: Vec<ActiveScanJob>,
}

pub struct ScannerState {
    pub server_port: u16,
    store: Arc<StoreState>,
    app: AppHandle,
    inner: Mutex<QueueInner>,
}

impl ScannerState {
    pub fn start(app: AppHandle, store: Arc<StoreState>) -> Arc<Self> {
        let mut bound_listener = None;
        let mut port_used = DEFAULT_RECEIVER_PORT;
        for port in DEFAULT_RECEIVER_PORT..=(DEFAULT_RECEIVER_PORT + 10) {
            if let Ok(listener) = TcpListener::bind(("127.0.0.1", port)) {
                bound_listener = Some(listener);
                port_used = port;
                break;
            }
        }

        let scanner = Arc::new(Self {
            server_port: port_used,
            store,
            app,
            inner: Mutex::new(QueueInner {
                concurrency: 3,
                auto_appeal: true,
                ..Default::default()
            }),
        });

        // 1. Zero-extension native Windows UI Automation watcher (auto-detect, auto-appeal, auto-close tab)
        spawn_uia_watcher(Arc::clone(&scanner));

        // 2. Local HTTP receiver kept active as optional instant channel
        if let Some(listener) = bound_listener {
            let s_http = Arc::clone(&scanner);
            thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let s_req = Arc::clone(&s_http);
                    thread::spawn(move || {
                        handle_http_connection(stream, &s_req);
                    });
                }
            });
        }

        // 3. Watchdog thread: prevents stuck jobs from stalling the queue
        let s_watch = Arc::clone(&scanner);
        thread::spawn(move || loop {
            thread::sleep(Duration::from_secs(2));
            s_watch.check_timeouts();
        });

        scanner
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn active_jobs_snapshot(&self) -> Vec<ActiveScanJob> {
        let q = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !q.running {
            return Vec::new();
        }
        q.active_jobs.clone()
    }

    pub fn snapshot(&self) -> ScanQueueSnapshot {
        let q = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        ScanQueueSnapshot {
            running: q.running,
            server_port: self.server_port,
            concurrency: q.concurrency,
            auto_appeal: q.auto_appeal,
            total: q.total,
            completed: q.completed,
            active_jobs: q.active_jobs.clone(),
            queued_count: q.pending.len(),
            active_found: q.active_found,
            suspended_found: q.suspended_found,
            appealed_found: q.appealed_found,
            manual_found: q.manual_found,
        }
    }

    fn emit_update(&self) {
        let snap = self.snapshot();
        let _ = self.app.emit("ag-scan-updated", snap);
    }

    pub fn start_scan(
        self: &Arc<Self>,
        targets: Vec<ScanTarget>,
        concurrency: usize,
        auto_appeal: bool,
    ) -> Result<ScanQueueSnapshot, String> {
        if targets.is_empty() {
            return Err("Tidak ada akun/profil yang dipilih untuk discan".to_string());
        }

        {
            let st = self
                .store
                .data
                .lock()
                .map_err(|_| "Gagal mengunci state".to_string())?;
            resolve_chrome_exe(&st.settings.chrome_exe_override)?;
        }

        let threads = concurrency.clamp(1, 5);
        {
            let mut q = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            q.running = true;
            q.concurrency = threads;
            q.auto_appeal = auto_appeal;
            q.total = targets.len();
            q.completed = 0;
            q.active_found = 0;
            q.suspended_found = 0;
            q.appealed_found = 0;
            q.manual_found = 0;
            q.active_jobs.clear();
            q.pending = targets.into_iter().collect();
        }

        self.dispatch_available_slots();
        self.emit_update();
        Ok(self.snapshot())
    }

    pub fn stop_scan(&self) -> ScanQueueSnapshot {
        {
            let mut q = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            q.running = false;
            q.pending.clear();
            q.active_jobs.clear();
        }
        self.emit_update();
        self.snapshot()
    }

    pub fn set_manual_status(
        &self,
        directory: &str,
        email: &str,
        status: &str,
    ) -> Result<(), String> {
        let norm = normalize_ag_status(status);
        let key = ag_status_key(directory, email);
        let mut st = self
            .store
            .data
            .lock()
            .map_err(|_| "Gagal mengunci state".to_string())?;
        if norm.is_empty() {
            st.ag_statuses.remove(&key);
        } else {
            st.ag_statuses.insert(
                key,
                AgStatusRecord {
                    status: norm.to_string(),
                    checked_at: now_unix_secs(),
                    source: "manual".to_string(),
                    appealed: false,
                },
            );
        }
        self.store.save_locked(&st)?;
        drop(st);
        self.emit_update();
        Ok(())
    }

    pub fn resolve_job(
        self: &Arc<Self>,
        job_id: Option<&str>,
        reported_email: Option<&str>,
        reported_authuser: Option<u32>,
        status: &str,
        appealed: bool,
        source: &str,
    ) -> bool {
        let norm_status = normalize_ag_status(status);
        if norm_status.is_empty() {
            return false;
        }

        let matched_job: Option<ActiveScanJob> = {
            let mut q = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let mut found_idx = None;

            if let Some(jid) = job_id.filter(|s| !s.trim().is_empty()) {
                found_idx = q.active_jobs.iter().position(|j| j.job_id == jid.trim());
            }

            if found_idx.is_none() {
                if let Some(em) = reported_email.filter(|s| !s.trim().is_empty()) {
                    let em_lc = em.trim().to_lowercase();
                    found_idx = q
                        .active_jobs
                        .iter()
                        .position(|j| j.email.trim().to_lowercase() == em_lc);
                }
            }

            if found_idx.is_none() && q.active_jobs.len() == 1 {
                if reported_authuser.is_none() || q.active_jobs[0].authuser == reported_authuser {
                    found_idx = Some(0);
                }
            }

            if let Some(idx) = found_idx {
                let job = q.active_jobs.remove(idx);
                q.completed += 1;
                match norm_status {
                    "active" => q.active_found += 1,
                    "suspended" => q.suspended_found += 1,
                    _ => q.manual_found += 1,
                }
                if appealed {
                    q.appealed_found += 1;
                }
                if q.active_jobs.is_empty() && q.pending.is_empty() {
                    q.running = false;
                }
                Some(job)
            } else {
                None
            }
        };

        if let Some(job) = matched_job {
            let save_email = if !job.email.trim().is_empty() {
                job.email.as_str()
            } else {
                reported_email.unwrap_or("")
            };
            let key = ag_status_key(&job.directory, save_email);
            if let Ok(mut st) = self.store.data.lock() {
                st.ag_statuses.insert(
                    key,
                    AgStatusRecord {
                        status: norm_status.to_string(),
                        checked_at: now_unix_secs(),
                        source: source.to_string(),
                        appealed,
                    },
                );
                let _ = self.store.save_locked(&st);
            }
            self.dispatch_available_slots();
            self.emit_update();
            return true;
        }

        false
    }

    fn dispatch_available_slots(self: &Arc<Self>) {
        let mut to_spawn: Vec<ActiveScanJob> = Vec::new();
        {
            let mut q = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !q.running {
                return;
            }
            while q.active_jobs.len() < q.concurrency {
                // Prefer a queued target from a different Chrome profile directory than active slots
                // so all 3 parallel workers operate on distinct visible windows simultaneously
                let pick_idx = q
                    .pending
                    .iter()
                    .position(|cand| {
                        !q.active_jobs
                            .iter()
                            .any(|a| a.directory.eq_ignore_ascii_case(&cand.directory))
                    })
                    .or_else(|| if q.pending.is_empty() { None } else { Some(0) });

                let Some(idx) = pick_idx else {
                    break;
                };
                let Some(target) = q.pending.remove(idx) else {
                    break;
                };

                let seq = JOB_SEQ.fetch_add(1, Ordering::Relaxed);
                let raw_name = if target.raw_profile_name.trim().is_empty() {
                    target.profile_name.clone()
                } else {
                    target.raw_profile_name.clone()
                };
                let job = ActiveScanJob {
                    job_id: format!("cb-{seq}"),
                    directory: target.directory,
                    profile_name: target.profile_name,
                    raw_profile_name: raw_name,
                    email: target.email,
                    authuser: target.authuser,
                    auto_appeal: q.auto_appeal,
                    started_at: now_unix_secs(),
                    custom_user_data_dir: target.custom_user_data_dir,
                };
                q.active_jobs.push(job.clone());
                to_spawn.push(job);
            }
            if q.active_jobs.is_empty() && q.pending.is_empty() {
                q.running = false;
            }
        }

        if to_spawn.is_empty() {
            return;
        }

        let scanner = Arc::clone(self);
        thread::spawn(move || {
            let (chrome_exe, user_data_override) = {
                let Ok(st) = scanner.store.data.lock() else {
                    return;
                };
                let Ok(exe) = resolve_chrome_exe(&st.settings.chrome_exe_override) else {
                    return;
                };
                (exe, st.settings.user_data_dir_override.clone())
            };

            for (idx, job) in to_spawn.into_iter().enumerate() {
                if idx > 0 {
                    thread::sleep(Duration::from_millis(450));
                }
                let url = build_appeal_url(
                    job.authuser,
                    &job.email,
                    Some(&job.job_id),
                    job.auto_appeal,
                );
                let spawn_res = if !job.custom_user_data_dir.trim().is_empty() {
                    spawn_custom_profile(
                        &chrome_exe,
                        &job.custom_user_data_dir,
                        false,
                        "--force-renderer-accessibility",
                        &url,
                    )
                } else {
                    spawn_standard_profile(
                        &chrome_exe,
                        &user_data_override,
                        &job.directory,
                        false,
                        "--force-renderer-accessibility",
                        &url,
                    )
                };
                if spawn_res.is_err() {
                    scanner.resolve_job(
                        Some(&job.job_id),
                        None,
                        None,
                        "need_manual",
                        false,
                        "error",
                    );
                }
            }
        });
    }

    fn check_timeouts(self: &Arc<Self>) {
        let now = now_unix_secs();
        let expired: Vec<ActiveScanJob> = {
            let q = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !q.running {
                return;
            }
            q.active_jobs
                .iter()
                .filter(|j| now.saturating_sub(j.started_at) >= JOB_TIMEOUT_SECS)
                .cloned()
                .collect()
        };

        for job in expired {
            self.resolve_job(
                Some(&job.job_id),
                None,
                None,
                "need_manual",
                false,
                "timeout",
            );
        }
    }
}

pub fn normalize_ag_status(raw: &str) -> &'static str {
    match raw.trim().to_lowercase().as_str() {
        "active" | "ok" | "alive" | "hidup" => "active",
        "suspended" | "suspend" => "suspended",
        "need_manual" | "manual" | "timeout" => "need_manual",
        _ => "",
    }
}

fn write_http_response(stream: &mut TcpStream, status_line: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status_line}\r\n\
         Content-Type: application/json; charset=utf-8\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n\
         Access-Control-Allow-Headers: Content-Type\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n\
         {body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn read_full_http_request(stream: &mut TcpStream) -> Option<String> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let mut data = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    let mut header_end: Option<usize> = None;
    let mut content_length: usize = 0;

    loop {
        let Ok(n) = stream.read(&mut chunk) else {
            break;
        };
        if n == 0 {
            break;
        }
        data.extend_from_slice(&chunk[..n]);
        if data.len() > 65536 {
            break;
        }

        if header_end.is_none() {
            if let Some(pos) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                let end = pos + 4;
                header_end = Some(end);
                let headers_str = String::from_utf8_lossy(&data[..pos]);
                for line in headers_str.lines() {
                    if let Some((k, v)) = line.split_once(':') {
                        if k.trim().eq_ignore_ascii_case("content-length") {
                            content_length = v.trim().parse::<usize>().unwrap_or(0);
                        }
                    }
                }
            }
        }

        if let Some(end) = header_end {
            if data.len() >= end + content_length {
                break;
            }
        }
    }

    if data.is_empty() {
        None
    } else {
        Some(String::from_utf8_lossy(&data).into_owned())
    }
}

fn handle_http_connection(mut stream: TcpStream, scanner: &Arc<ScannerState>) {
    let Some(req) = read_full_http_request(&mut stream) else {
        return;
    };

    let first_line = req.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");

    if method == "OPTIONS" {
        write_http_response(&mut stream, "204 No Content", "");
        return;
    }

    if method == "GET" && path.starts_with("/api/ping") {
        let snap = scanner.snapshot();
        let body = format!(
            r#"{{"ok":true,"app":"ChromeBox","port":{},"running":{},"autoAppeal":{}}}"#,
            snap.server_port, snap.running, snap.auto_appeal
        );
        write_http_response(&mut stream, "200 OK", &body);
        return;
    }

    if method == "POST" && path.starts_with("/api/ag-result") {
        let body_str = req.split("\r\n\r\n").nth(1).unwrap_or("").trim();
        let Ok(payload) = serde_json::from_str::<ExtensionReportPayload>(body_str) else {
            write_http_response(
                &mut stream,
                "400 Bad Request",
                r#"{"ok":false,"error":"invalid json"}"#,
            );
            return;
        };

        let should_close = scanner.resolve_job(
            payload.job_id.as_deref(),
            payload.email.as_deref(),
            payload.authuser,
            &payload.status,
            payload.appealed,
            "extension",
        );

        let resp = format!(r#"{{"ok":true,"shouldClose":{should_close}}}"#);
        write_http_response(&mut stream, "200 OK", &resp);
        return;
    }

    write_http_response(&mut stream, "404 Not Found", r#"{"ok":false}"#);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_appeal_url() {
        assert_eq!(
            build_appeal_url(Some(2), "a@b.com", Some("cb-7"), true),
            "https://antigravity.google.com/appeal?authuser=2&cb_job=cb-7&cb_appeal=1"
        );
        assert_eq!(
            build_appeal_url(None, "user@test.com", Some("cb-8"), false),
            "https://antigravity.google.com/appeal?authuser=user%40test.com&cb_job=cb-8&cb_appeal=0"
        );
        assert_eq!(
            build_appeal_url(Some(0), "", None, true),
            "https://antigravity.google.com/appeal?authuser=0"
        );
    }

    #[test]
    fn test_normalize_ag_status() {
        assert_eq!(normalize_ag_status("active"), "active");
        assert_eq!(normalize_ag_status("SUSPENDED"), "suspended");
        assert_eq!(normalize_ag_status("need_manual"), "need_manual");
        assert_eq!(normalize_ag_status("clear"), "");
    }
}
