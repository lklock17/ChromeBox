#[cfg(windows)]
use crate::auto_login::generate_totp_now;
use crate::auto_login::AutoLoginCredentials;
#[cfg(windows)]
use crate::chrome::{find_existing_custom_profile_hwnd, find_existing_standard_profile_hwnd};
use crate::chrome::{spawn_custom_profile, spawn_standard_profile};
use crate::logger::AppLogger;
use crate::store::{ag_status_key, ForwarderRecord, StoreState};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

static FWD_JOB_SEQ: AtomicU64 = AtomicU64::new(1);

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(windows)]
fn curl_exe_path() -> &'static str {
    let sys_curl = std::path::Path::new(r"C:\Windows\System32\curl.exe");
    if sys_curl.is_file() {
        r"C:\Windows\System32\curl.exe"
    } else {
        "curl.exe"
    }
}

#[cfg(not(windows))]
fn curl_exe_path() -> &'static str {
    "curl"
}

fn apply_no_window(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

pub fn normalize_mail_base_url(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        "https://mail.devcurl.me".to_string()
    } else {
        trimmed.to_string()
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedInbox {
    pub id: String,
    pub address: String,
    pub expires_at: String,
    pub share_token: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MailMessage {
    pub id: String,
    pub from_address: String,
    pub from_name: String,
    pub subject: String,
    pub received_at: String,
    pub otp: String,
    pub verification_link: String,
    pub links: Vec<String>,
    pub text: String,
    pub html: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GmailForwardConfirm {
    pub message_id: String,
    pub code: String,
    pub link: String,
    pub subject: String,
    pub from: String,
    pub received_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxCheckResult {
    pub address: String,
    pub count: usize,
    pub latest_otp: String,
    pub latest_link: String,
    pub gmail_confirm: Option<GmailForwardConfirm>,
    pub recent_subjects: Vec<String>,
}

fn curl_http_request(
    method: &str,
    url: &str,
    api_key: &str,
    json_body: Option<&str>,
    timeout_secs: u32,
) -> Result<(u16, String), String> {
    let mut cmd = Command::new(curl_exe_path());
    apply_no_window(&mut cmd);
    cmd.arg("-sS")
        .arg("-X")
        .arg(method)
        .arg("--max-time")
        .arg(timeout_secs.to_string())
        .arg("-w")
        .arg("\n__CB_HTTP_STATUS__:%{http_code}");

    let key = api_key.trim();
    if !key.is_empty() {
        cmd.arg("-H").arg(format!("Authorization: Bearer {key}"));
    }
    if let Some(body) = json_body {
        cmd.arg("-H")
            .arg("Content-Type: application/json")
            .arg("-d")
            .arg(body);
    }
    cmd.arg(url);

    let out = cmd
        .output()
        .map_err(|e| format!("Gagal menjalankan curl untuk mail API: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "Gagal menghubungi server mail API".to_string()
        } else {
            format!("Koneksi mail API gagal: {stderr}")
        });
    }

    let raw = String::from_utf8_lossy(&out.stdout).to_string();
    let marker = "\n__CB_HTTP_STATUS__:";
    if let Some(idx) = raw.rfind(marker) {
        let body = raw[..idx].to_string();
        let code_str = raw[idx + marker.len()..].trim();
        let code = code_str.parse::<u16>().unwrap_or(0);
        Ok((code, body))
    } else {
        Ok((0, raw))
    }
}

pub fn parse_domains_json(raw: &str) -> Result<Vec<String>, String> {
    let json: Value =
        serde_json::from_str(raw).map_err(|e| format!("Format JSON domains tidak valid: {e}"))?;
    let domains = json
        .get("domains")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Ok(domains)
}

pub fn parse_messages_json(raw: &str) -> Result<Vec<MailMessage>, String> {
    let json: Value =
        serde_json::from_str(raw).map_err(|e| format!("Format JSON inbox tidak valid: {e}"))?;
    let arr = match json.get("messages").and_then(Value::as_array) {
        Some(a) => a,
        None => return Ok(Vec::new()),
    };

    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let from_obj = item.get("from");
        let from_address = from_obj
            .and_then(|f| f.get("address"))
            .and_then(Value::as_str)
            .or_else(|| item.get("from_address").and_then(Value::as_str))
            .unwrap_or("")
            .trim()
            .to_string();
        let from_name = from_obj
            .and_then(|f| f.get("name"))
            .and_then(Value::as_str)
            .or_else(|| item.get("from_name").and_then(Value::as_str))
            .unwrap_or("")
            .trim()
            .to_string();

        let links = item
            .get("links")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let text = item
            .get("text")
            .or_else(|| item.get("text_body"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let html = item
            .get("html")
            .or_else(|| item.get("html_body"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        out.push(MailMessage {
            id: item
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string(),
            from_address,
            from_name,
            subject: item
                .get("subject")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string(),
            received_at: item
                .get("received_at")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string(),
            otp: item
                .get("otp")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string(),
            verification_link: item
                .get("verification_link")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string(),
            links,
            text,
            html,
        });
    }
    Ok(out)
}

pub fn mail_list_domains(base_url: &str) -> Result<Vec<String>, String> {
    let base = normalize_mail_base_url(base_url);
    let url = format!("{base}/api/public/v1/domains");
    let (status, body) = curl_http_request("GET", &url, "", None, 15)?;
    if !(200..300).contains(&status) {
        return Err(format!("Gagal mengambil daftar domain (HTTP {status})"));
    }
    parse_domains_json(&body)
}

pub fn mail_create_inbox(
    base_url: &str,
    api_key: &str,
    username: &str,
    domain: &str,
    make_permanent: bool,
) -> Result<CreatedInbox, String> {
    let base = normalize_mail_base_url(base_url);
    let url = format!("{base}/api/public/v1/inboxes");

    let mut payload = serde_json::Map::new();
    let u = username.trim();
    if !u.is_empty() {
        payload.insert("username".to_string(), Value::String(u.to_string()));
    }
    let d = domain.trim();
    if !d.is_empty() {
        payload.insert("domain".to_string(), Value::String(d.to_string()));
    }
    let json_body = serde_json::to_string(&Value::Object(payload))
        .map_err(|e| format!("Gagal menyusun request inbox: {e}"))?;

    let (status, body) = curl_http_request("POST", &url, api_key, Some(&json_body), 20)?;
    if !(200..300).contains(&status) {
        let detail = serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|v| {
                v.get("error")
                    .or_else(|| v.get("message"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| format!("HTTP {status}"));
        return Err(format!("Gagal membuat inbox baru: {detail}"));
    }

    let json: Value = serde_json::from_str(&body)
        .map_err(|e| format!("Format respons pembuatan inbox tidak valid: {e}"))?;
    let id = json
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let address = json
        .get("address")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let expires_at = json
        .get("expires_at")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    if address.is_empty() {
        return Err("Server mail API tidak mengembalikan alamat email".to_string());
    }

    let mut share_token = String::new();
    if make_permanent && !api_key.trim().is_empty() && !id.is_empty() {
        let share_url = format!("{base}/api/db/inboxes/{id}/share");
        if let Ok((s_status, s_body)) = curl_http_request("POST", &share_url, api_key, Some("{}"), 15)
        {
            if (200..300).contains(&s_status) {
                if let Ok(s_json) = serde_json::from_str::<Value>(&s_body) {
                    share_token = s_json
                        .get("token")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                }
            }
        }
    }

    Ok(CreatedInbox {
        id,
        address,
        expires_at,
        share_token,
    })
}

pub fn encode_inbox_address_path(addr: &str) -> String {
    let mut out = String::with_capacity(addr.len() + 8);
    for b in addr.bytes() {
        match b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'~'
            | b'+'
            | b'@' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn mail_fetch_messages(
    base_url: &str,
    api_key: &str,
    address: &str,
    limit: usize,
) -> Result<Vec<MailMessage>, String> {
    let addr = address.trim();
    if addr.is_empty() || !addr.contains('@') {
        return Err("Alamat email inbox tidak valid".to_string());
    }
    let base = normalize_mail_base_url(base_url);
    let capped = limit.clamp(1, 50);
    let url = format!(
        "{base}/api/public/v1/inboxes/{}?limit={capped}",
        encode_inbox_address_path(addr)
    );
    let (status, body) = curl_http_request("GET", &url, api_key, None, 15)?;
    if status == 404 || status == 410 {
        return Ok(Vec::new());
    }
    if !(200..300).contains(&status) {
        return Err(format!("Gagal membaca inbox {addr} (HTTP {status})"));
    }
    parse_messages_json(&body)
}

fn extract_digits_after_label(text: &str, labels_lc: &[&str]) -> Option<String> {
    let text_lc = text.to_lowercase();
    for label in labels_lc {
        let mut start = 0usize;
        while let Some(pos) = text_lc[start..].find(label) {
            let abs = start + pos + label.len();
            let tail = &text[abs..];
            let mut started_digits = false;
            let mut digits = String::new();
            let mut skipped = 0usize;
            for ch in tail.chars() {
                if ch.is_ascii_digit() {
                    started_digits = true;
                    digits.push(ch);
                    if digits.len() >= 10 {
                        break;
                    }
                } else if started_digits {
                    break;
                } else if matches!(ch, ' ' | '\t' | '\r' | '\n' | ':' | '#' | '-' | '\u{00a0}') {
                    skipped += 1;
                    if skipped > 12 {
                        break;
                    }
                } else {
                    break;
                }
            }
            if (8..=10).contains(&digits.len()) {
                return Some(digits);
            }
            start = abs;
        }
    }
    None
}

fn extract_standalone_nine_digit_code(text: &str) -> Option<String> {
    for raw_tok in text.split_whitespace() {
        let low = raw_tok.to_lowercase();
        if low.starts_with("http://") || low.starts_with("https://") {
            continue;
        }
        let cleaned = raw_tok.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        if (8..=10).contains(&cleaned.len()) && cleaned.chars().all(|c| c.is_ascii_digit()) {
            if cleaned.len() == 9 {
                return Some(cleaned.to_string());
            }
        }
    }
    None
}

fn is_gmail_vf_link(url: &str) -> bool {
    let low = url.to_lowercase();
    low.contains("mail-settings.google.com/mail/vf-")
        || low.contains("isolated.mail.google.com/mail/vf-")
        || low.contains("mail.google.com/mail/vf-")
}

fn is_cancel_vf_link(url: &str) -> bool {
    let low = url.to_lowercase();
    low.contains("/vf-%5b") && low.contains("cancel")
        || low.contains("vf-cancel")
        || low.contains("action=cancel")
}

fn scan_vf_link_in_raw(raw: &str) -> Option<String> {
    let prefixes = [
        "https://mail-settings.google.com/mail/vf-",
        "https://isolated.mail.google.com/mail/vf-",
        "https://mail.google.com/mail/vf-",
    ];
    let mut fallback: Option<String> = None;
    for prefix in prefixes {
        let mut offset = 0usize;
        while let Some(pos) = raw[offset..].find(prefix) {
            let abs = offset + pos;
            let rest = &raw[abs..];
            let end = rest
                .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | ')'))
                .unwrap_or(rest.len());
            let candidate = rest[..end]
                .trim_end_matches(|c: char| matches!(c, '.' | ',' | ';'))
                .replace("&amp;", "&");
            if !candidate.is_empty() {
                if !is_cancel_vf_link(&candidate) {
                    return Some(candidate);
                }
                if fallback.is_none() {
                    fallback = Some(candidate);
                }
            }
            offset = abs + prefix.len();
        }
    }
    fallback
}

pub fn extract_gmail_forwarding_confirmation(msg: &MailMessage) -> Option<GmailForwardConfirm> {
    let from_lc = msg.from_address.to_lowercase();
    let subj_lc = msg.subject.to_lowercase();
    let text_lc = msg.text.to_lowercase();
    let html_lc = msg.html.to_lowercase();

    let looks_like_gmail_forward = from_lc.contains("forwarding-noreply@google.com")
        || (from_lc.contains("google.com")
            && (subj_lc.contains("forwarding")
                || subj_lc.contains("penerusan")
                || text_lc.contains("forwarding")
                || text_lc.contains("penerusan")))
        || subj_lc.contains("forwarding confirmation")
        || subj_lc.contains("konfirmasi penerusan")
        || text_lc.contains("mail-settings.google.com/mail/vf-")
        || text_lc.contains("isolated.mail.google.com/mail/vf-")
        || html_lc.contains("mail-settings.google.com/mail/vf-")
        || html_lc.contains("isolated.mail.google.com/mail/vf-");

    if !looks_like_gmail_forward {
        return None;
    }

    let labels = [
        "confirmation code",
        "kode konfirmasi",
        "verification code",
        "kode verifikasi",
        "code:",
        "kode:",
    ];

    let mut code = extract_digits_after_label(&msg.text, &labels)
        .or_else(|| extract_digits_after_label(&msg.subject, &labels))
        .unwrap_or_default();

    if code.is_empty() {
        let api_otp = msg.otp.trim();
        if (6..=10).contains(&api_otp.len()) && api_otp.chars().all(|c| c.is_ascii_digit()) {
            code = api_otp.to_string();
        }
    }
    if code.is_empty() {
        if let Some(found) = extract_standalone_nine_digit_code(&msg.text) {
            code = found;
        }
    }

    let mut link = String::new();
    if is_gmail_vf_link(&msg.verification_link) && !is_cancel_vf_link(&msg.verification_link) {
        link = msg.verification_link.trim().to_string();
    }
    if link.is_empty() {
        if let Some(found) = msg
            .links
            .iter()
            .find(|u| is_gmail_vf_link(u) && !is_cancel_vf_link(u))
        {
            link = found.trim().to_string();
        }
    }
    if link.is_empty() {
        if let Some(found) = scan_vf_link_in_raw(&msg.text)
            .or_else(|| scan_vf_link_in_raw(&msg.html))
        {
            link = found;
        }
    }

    if code.is_empty() && link.is_empty() {
        return None;
    }

    Some(GmailForwardConfirm {
        message_id: msg.id.clone(),
        code,
        link,
        subject: msg.subject.clone(),
        from: msg.from_address.clone(),
        received_at: msg.received_at.clone(),
    })
}

pub fn mail_check_inbox_summary(
    base_url: &str,
    api_key: &str,
    address: &str,
) -> Result<InboxCheckResult, String> {
    let msgs = mail_fetch_messages(base_url, api_key, address, 10)?;
    let gmail_confirm = msgs
        .iter()
        .find_map(extract_gmail_forwarding_confirmation);

    let latest_otp = gmail_confirm
        .as_ref()
        .map(|g| g.code.clone())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            msgs.iter()
                .map(|m| m.otp.trim())
                .find(|s| !s.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_default();

    let latest_link = gmail_confirm
        .as_ref()
        .map(|g| g.link.clone())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            msgs.iter()
                .map(|m| m.verification_link.trim())
                .find(|s| !s.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_default();

    let recent_subjects = msgs
        .iter()
        .take(5)
        .map(|m| m.subject.clone())
        .filter(|s| !s.is_empty())
        .collect();

    Ok(InboxCheckResult {
        address: address.trim().to_string(),
        count: msgs.len(),
        latest_otp,
        latest_link,
        gmail_confirm,
        recent_subjects,
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForwarderJobSnapshot {
    pub job_id: String,
    pub directory: String,
    pub source_email: String,
    pub target_email: String,
    pub authuser: u32,
    pub has_creds: bool,
    /// "launching" | "running" | "waiting_otp" | "waiting_manual" | "success" | "failed" | "cancelled"
    pub status: String,
    pub step: String,
    pub confirmation_code: String,
    pub confirmation_link: String,
    pub started_at: u64,
    pub updated_at: u64,
}

pub struct ForwarderJobParams {
    pub chrome_exe: PathBuf,
    pub user_data_override: String,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub real_udd: PathBuf,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub custom_udds: Vec<String>,
    pub directory: String,
    pub is_custom: bool,
    pub custom_user_data_dir: String,
    pub extra_launch_args: String,
    pub source_email: String,
    pub authuser: u32,
    pub target_email: String,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub creds: Option<AutoLoginCredentials>,
    pub mail_base_url: String,
    pub mail_api_key: String,
    pub share_token: String,
}

pub struct ForwarderState {
    app: AppHandle,
    store: Arc<StoreState>,
    logger: Arc<AppLogger>,
    jobs: Mutex<Vec<ForwarderJobSnapshot>>,
    cancelled: Mutex<HashSet<String>>,
    #[cfg_attr(not(windows), allow(dead_code))]
    launch_gate: Mutex<()>,
}

impl ForwarderState {
    pub fn new(app: AppHandle, store: Arc<StoreState>, logger: Arc<AppLogger>) -> Arc<Self> {
        Arc::new(Self {
            app,
            store,
            logger,
            jobs: Mutex::new(Vec::new()),
            cancelled: Mutex::new(HashSet::new()),
            launch_gate: Mutex::new(()),
        })
    }

    pub fn snapshot(&self) -> Vec<ForwarderJobSnapshot> {
        self.jobs
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    fn emit_snapshot(&self) {
        let snap = self.snapshot();
        let _ = self.app.emit("forwarder-updated", snap);
    }

    fn is_cancelled(&self, job_id: &str) -> bool {
        self.cancelled
            .lock()
            .map(|g| g.contains(job_id))
            .unwrap_or(false)
    }

    fn update_job(&self, job_id: &str, status: &str, step: impl Into<String>) {
        let step_str = step.into();
        let mut prev_step = String::new();
        let mut prev_status = String::new();
        if let Ok(mut jobs) = self.jobs.lock() {
            if let Some(j) = jobs.iter_mut().find(|x| x.job_id == job_id) {
                prev_step = j.step.clone();
                prev_status = j.status.clone();
                j.status = status.to_string();
                j.step = step_str.clone();
                j.updated_at = now_unix_secs();
            }
        }
        if prev_step != step_str || prev_status != status {
            let lvl = match status {
                "success" => "success",
                "failed" => "error",
                "waiting_manual" | "cancelled" => "warn",
                _ => "info",
            };
            self.logger.log(lvl, "forwarder", format!("[{job_id}] {step_str}"));
        }
        self.emit_snapshot();
    }

    fn update_job_verification(&self, job_id: &str, code: &str, link: &str) {
        if let Ok(mut jobs) = self.jobs.lock() {
            if let Some(j) = jobs.iter_mut().find(|x| x.job_id == job_id) {
                if !code.is_empty() {
                    j.confirmation_code = code.to_string();
                }
                if !link.is_empty() {
                    j.confirmation_link = link.to_string();
                }
                j.updated_at = now_unix_secs();
            }
        }
        self.emit_snapshot();
    }

    fn persist_forwarder_result(
        &self,
        directory: &str,
        source_email: &str,
        target_email: &str,
        status: &str,
        last_otp: &str,
        last_link: &str,
        share_token: &str,
    ) {
        if let Ok(mut state) = self.store.data.lock() {
            let key = ag_status_key(directory, source_email);
            let existing_share = state
                .forwarders
                .get(&key)
                .map(|r| r.share_token.clone())
                .unwrap_or_default();
            state.forwarders.insert(
                key,
                ForwarderRecord {
                    target_email: target_email.trim().to_string(),
                    status: status.to_string(),
                    updated_at: now_unix_secs(),
                    last_otp: last_otp.trim().to_string(),
                    last_link: last_link.trim().to_string(),
                    share_token: if !share_token.trim().is_empty() {
                        share_token.trim().to_string()
                    } else {
                        existing_share
                    },
                },
            );
            let _ = self.store.save_locked(&state);
        }
    }

    pub fn cancel_job(&self, job_id: &str) -> Vec<ForwarderJobSnapshot> {
        if let Ok(mut c) = self.cancelled.lock() {
            c.insert(job_id.to_string());
        }
        self.update_job(job_id, "cancelled", "Dihentikan oleh pengguna");
        self.snapshot()
    }

    pub fn dismiss_job(&self, job_id: &str) -> Vec<ForwarderJobSnapshot> {
        if let Ok(mut jobs) = self.jobs.lock() {
            jobs.retain(|j| j.job_id != job_id);
        }
        if let Ok(mut c) = self.cancelled.lock() {
            c.remove(job_id);
        }
        let snap = self.snapshot();
        let _ = self.app.emit("forwarder-updated", snap.clone());
        snap
    }

    pub fn start_job(self: &Arc<Self>, params: ForwarderJobParams) -> Result<ForwarderJobSnapshot, String> {
        let seq = FWD_JOB_SEQ.fetch_add(1, Ordering::Relaxed);
        let job_id = format!("fwd-{seq}");
        let now = now_unix_secs();

        let job = ForwarderJobSnapshot {
            job_id: job_id.clone(),
            directory: params.directory.clone(),
            source_email: params.source_email.clone(),
            target_email: params.target_email.clone(),
            authuser: params.authuser,
            has_creds: params.creds.is_some(),
            status: "launching".to_string(),
            step: format!("Membuka pengaturan Forwarding Gmail → {}...", params.target_email),
            confirmation_code: String::new(),
            confirmation_link: String::new(),
            started_at: now,
            updated_at: now,
        };

        if let Ok(mut jobs) = self.jobs.lock() {
            if jobs.len() >= 10 {
                if let Some(idx) = jobs
                    .iter()
                    .position(|j| matches!(j.status.as_str(), "success" | "failed" | "cancelled"))
                {
                    jobs.remove(idx);
                }
            }
            jobs.push(job.clone());
        }
        self.emit_snapshot();

        let mgr = Arc::clone(self);
        thread::spawn(move || {
            run_forwarder_worker(mgr, job_id, params);
        });

        Ok(job)
    }
}

fn find_new_confirm_message(
    base_url: &str,
    api_key: &str,
    target_email: &str,
    source_email: &str,
    baseline_ids: &HashSet<String>,
) -> Result<Option<GmailForwardConfirm>, String> {
    let msgs = mail_fetch_messages(base_url, api_key, target_email, 12)?;
    let source_email_lc = source_email.trim().to_lowercase();
    let new_msgs: Vec<&MailMessage> = msgs
        .iter()
        .filter(|msg| msg.id.is_empty() || !baseline_ids.contains(&msg.id))
        .collect();

    // Pass 1: prefer confirmation message explicitly referencing source_email (for shared inboxes)
    if !source_email_lc.is_empty() {
        for msg in &new_msgs {
            let mentions_source = msg.subject.to_lowercase().contains(&source_email_lc)
                || msg.text.to_lowercase().contains(&source_email_lc)
                || msg.html.to_lowercase().contains(&source_email_lc);
            if mentions_source {
                if let Some(confirm) = extract_gmail_forwarding_confirmation(msg) {
                    return Ok(Some(confirm));
                }
            }
        }
    }

    // Pass 2: fallback to any new Gmail forwarding confirmation message
    for msg in &new_msgs {
        if let Some(confirm) = extract_gmail_forwarding_confirmation(msg) {
            return Ok(Some(confirm));
        }
    }
    Ok(None)
}

#[cfg(windows)]
mod win_forwarder {
    use super::*;
    use std::mem::ManuallyDrop;
    use windows::core::{BOOL, BSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    };
    use windows::Win32::System::Variant::{
        VariantClear, VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_I4,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, ExpandCollapseState_Collapsed, ExpandCollapseState_Expanded,
        IUIAutomation, IUIAutomationCondition, IUIAutomationElement,
        IUIAutomationExpandCollapsePattern, IUIAutomationInvokePattern,
        IUIAutomationLegacyIAccessiblePattern, IUIAutomationSelectionItemPattern,
        IUIAutomationValuePattern, TreeScope_Descendants, UIA_ButtonControlTypeId,
        UIA_ComboBoxControlTypeId, UIA_ControlTypePropertyId, UIA_DocumentControlTypeId,
        UIA_EditControlTypeId, UIA_ExpandCollapsePatternId, UIA_HyperlinkControlTypeId,
        UIA_InvokePatternId, UIA_LegacyIAccessiblePatternId, UIA_ListItemControlTypeId,
        UIA_RadioButtonControlTypeId, UIA_SelectionItemPatternId, UIA_TabItemControlTypeId,
        UIA_TextControlTypeId, UIA_ValuePatternId,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowRect, GetWindowTextW, IsWindow, IsWindowVisible,
    };

    struct OwnedVariant(VARIANT);

    impl OwnedVariant {
        fn from_i32(val: i32) -> Self {
            Self(VARIANT {
                Anonymous: VARIANT_0 {
                    Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                        vt: VT_I4,
                        wReserved1: 0,
                        wReserved2: 0,
                        wReserved3: 0,
                        Anonymous: VARIANT_0_0_0 { lVal: val },
                    }),
                },
            })
        }
        fn as_ref(&self) -> &VARIANT {
            &self.0
        }
    }

    impl Drop for OwnedVariant {
        fn drop(&mut self) {
            unsafe {
                let _ = VariantClear(&mut self.0);
            }
        }
    }

    struct FwdUiaConds {
        doc: IUIAutomationCondition,
        edit: IUIAutomationCondition,
        combo_box: IUIAutomationCondition,
        button: IUIAutomationCondition,
        radio: IUIAutomationCondition,
        link: IUIAutomationCondition,
        list_item: IUIAutomationCondition,
        tab_item: IUIAutomationCondition,
        text: IUIAutomationCondition,
    }

    impl FwdUiaConds {
        unsafe fn new(uia: &IUIAutomation) -> Result<Self, String> {
            let v_doc = OwnedVariant::from_i32(UIA_DocumentControlTypeId.0);
            let v_edit = OwnedVariant::from_i32(UIA_EditControlTypeId.0);
            let v_combo = OwnedVariant::from_i32(UIA_ComboBoxControlTypeId.0);
            let v_btn = OwnedVariant::from_i32(UIA_ButtonControlTypeId.0);
            let v_radio = OwnedVariant::from_i32(UIA_RadioButtonControlTypeId.0);
            let v_link = OwnedVariant::from_i32(UIA_HyperlinkControlTypeId.0);
            let v_li = OwnedVariant::from_i32(UIA_ListItemControlTypeId.0);
            let v_tab = OwnedVariant::from_i32(UIA_TabItemControlTypeId.0);
            let v_text = OwnedVariant::from_i32(UIA_TextControlTypeId.0);
            Ok(Self {
                doc: uia
                    .CreatePropertyCondition(UIA_ControlTypePropertyId, v_doc.as_ref())
                    .map_err(|e| e.to_string())?,
                edit: uia
                    .CreatePropertyCondition(UIA_ControlTypePropertyId, v_edit.as_ref())
                    .map_err(|e| e.to_string())?,
                combo_box: uia
                    .CreatePropertyCondition(UIA_ControlTypePropertyId, v_combo.as_ref())
                    .map_err(|e| e.to_string())?,
                button: uia
                    .CreatePropertyCondition(UIA_ControlTypePropertyId, v_btn.as_ref())
                    .map_err(|e| e.to_string())?,
                radio: uia
                    .CreatePropertyCondition(UIA_ControlTypePropertyId, v_radio.as_ref())
                    .map_err(|e| e.to_string())?,
                link: uia
                    .CreatePropertyCondition(UIA_ControlTypePropertyId, v_link.as_ref())
                    .map_err(|e| e.to_string())?,
                list_item: uia
                    .CreatePropertyCondition(UIA_ControlTypePropertyId, v_li.as_ref())
                    .map_err(|e| e.to_string())?,
                tab_item: uia
                    .CreatePropertyCondition(UIA_ControlTypePropertyId, v_tab.as_ref())
                    .map_err(|e| e.to_string())?,
                text: uia
                    .CreatePropertyCondition(UIA_ControlTypePropertyId, v_text.as_ref())
                    .map_err(|e| e.to_string())?,
            })
        }
    }

    fn norm(s: &str) -> String {
        s.replace(['’', '‘'], "'")
            .replace(['“', '”'], "\"")
            .to_lowercase()
    }

    fn is_address_bar(name_lc: &str) -> bool {
        name_lc.contains("address and search")
            || name_lc.contains("bilah alamat")
            || name_lc.contains("omnibox")
            || name_lc.contains("address bar")
    }

    fn is_search_box(name_lc: &str) -> bool {
        name_lc.contains("search mail")
            || name_lc.contains("telusuri email")
            || name_lc.contains("search in mail")
            || name_lc.contains("cari email")
            || name_lc.contains("telusuri di email")
            || name_lc == "search"
            || name_lc == "cari"
    }

    unsafe extern "system" fn enum_chrome_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let mut cls_buf = [0u16; 64];
        let cls_len = GetClassNameW(hwnd, &mut cls_buf);
        if cls_len <= 0 {
            return BOOL(1);
        }
        let cls = String::from_utf16_lossy(&cls_buf[..cls_len as usize]);
        if cls != "Chrome_WidgetWin_1" {
            return BOOL(1);
        }
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_ok() {
            if (rect.right - rect.left) < 120 || (rect.bottom - rect.top) < 80 {
                return BOOL(1);
            }
        }
        let mut title_buf = [0u16; 256];
        let title_len = GetWindowTextW(hwnd, &mut title_buf);
        let title = if title_len > 0 {
            String::from_utf16_lossy(&title_buf[..title_len as usize])
        } else {
            String::new()
        };
        let out = &mut *(lparam.0 as *mut Vec<(isize, String)>);
        out.push((hwnd.0 as isize, title));
        BOOL(1)
    }

    fn enum_chrome_hwnds() -> Vec<(isize, String)> {
        let mut out: Vec<(isize, String)> = Vec::new();
        let ptr = &mut out as *mut Vec<(isize, String)> as isize;
        unsafe {
            let _ = EnumWindows(Some(enum_chrome_cb), LPARAM(ptr));
        }
        out
    }

    /// 100% Zero-Mouse background UIA activation. Never calls SetCursorPos, SendInput, or SetForegroundWindow.
    unsafe fn background_click_el(el: &IUIAutomationElement) -> bool {
        if let Ok(ec) =
            el.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
        {
            if matches!(ec.CurrentExpandCollapseState(), Ok(s) if s == ExpandCollapseState_Collapsed) {
                if ec.Expand().is_ok() {
                    return true;
                }
            }
        }
        if let Ok(ip) = el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
            if ip.Invoke().is_ok() {
                return true;
            }
        }
        if let Ok(sel) =
            el.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
        {
            if sel.Select().is_ok() {
                return true;
            }
        }
        if let Ok(lp) = el.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
            UIA_LegacyIAccessiblePatternId,
        ) {
            if lp.DoDefaultAction().is_ok() {
                return true;
            }
        }
        false
    }

    /// 100% Zero-Mouse background text input via UIA ValuePattern::SetValue.
    unsafe fn background_fill_input(el: &IUIAutomationElement, val: &str, is_pw: bool) -> bool {
        if let Ok(vp) = el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) {
            if vp.SetValue(&BSTR::from(val)).is_ok() {
                thread::sleep(Duration::from_millis(120));
                if is_pw {
                    return true;
                }
                if let Ok(rb) = vp.CurrentValue() {
                    if rb.to_string().trim() == val.trim() {
                        return true;
                    }
                }
                return true;
            }
        }
        false
    }

    unsafe fn background_click_button(
        root: &IUIAutomationElement,
        conds: &FwdUiaConds,
        exact_names_lc: &[&str],
    ) -> bool {
        for cond in [&conds.button, &conds.link] {
            let Ok(els) = root.FindAll(TreeScope_Descendants, cond) else {
                continue;
            };
            let Ok(cnt) = els.Length() else {
                continue;
            };
            for i in 0..cnt.min(140) {
                let Ok(el) = els.GetElement(i) else {
                    continue;
                };
                if !el.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(false) {
                    continue;
                }
                let Ok(name) = el.CurrentName() else {
                    continue;
                };
                let nm = norm(name.to_string().trim());
                if exact_names_lc.iter().any(|&t| nm == t) && background_click_el(&el) {
                    return true;
                }
            }
        }
        false
    }

    unsafe fn background_click_contains(
        root: &IUIAutomationElement,
        conds: &FwdUiaConds,
        needles_lc: &[&str],
    ) -> bool {
        for cond in [&conds.button, &conds.link, &conds.list_item, &conds.text] {
            let Ok(els) = root.FindAll(TreeScope_Descendants, cond) else {
                continue;
            };
            let Ok(cnt) = els.Length() else {
                continue;
            };
            for i in 0..cnt.min(140) {
                let Ok(el) = els.GetElement(i) else {
                    continue;
                };
                if !el.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(false) {
                    continue;
                }
                let Ok(name) = el.CurrentName() else {
                    continue;
                };
                let nm = norm(name.to_string().trim());
                if needles_lc.iter().any(|&n| nm.contains(n)) && background_click_el(&el) {
                    return true;
                }
            }
        }
        false
    }

    unsafe fn handle_vf_confirm_page(
        root: &IUIAutomationElement,
        conds: &FwdUiaConds,
        cur_url: &str,
        page_text: &str,
    ) -> Option<bool> {
        let is_vf_page = cur_url.contains("vf-")
            || cur_url.contains("mail-settings.google.com")
            || page_text.contains("please confirm forwarding")
            || page_text.contains("harap konfirmasi penerusan")
            || page_text.contains("konfirmasi penerusan")
            || page_text.contains("confirmation success")
            || page_text.contains("may now forward mail")
            || page_text.contains("konfirmasi berhasil")
            || page_text.contains("sekarang dapat meneruskan email");
        if !is_vf_page {
            return None;
        }
        let already_confirmed = page_text.contains("confirmation success")
            || page_text.contains("may now forward mail")
            || page_text.contains("konfirmasi berhasil")
            || page_text.contains("sekarang dapat meneruskan email");
        if already_confirmed {
            return Some(true);
        }
        let clicked = background_click_button(root, conds, &["confirm", "konfirmasi"])
            || background_click_contains(root, conds, &["confirm", "konfirmasi"]);
        Some(clicked)
    }

    unsafe fn select_list_item_exact(
        scope: &IUIAutomationElement,
        conds: &FwdUiaConds,
        target_email_lc: &str,
    ) -> bool {
        let Ok(items) = scope.FindAll(TreeScope_Descendants, &conds.list_item) else {
            return false;
        };
        let Ok(cnt) = items.Length() else {
            return false;
        };
        for i in 0..cnt.min(100) {
            let Ok(item) = items.GetElement(i) else {
                continue;
            };
            let nm = item
                .CurrentName()
                .map(|b| norm(b.to_string().trim()))
                .unwrap_or_default();
            if nm.is_empty() || nm.starts_with("remove ") || nm.starts_with("hapus ") {
                continue;
            }
            if nm == target_email_lc {
                if let Ok(sel) = item
                    .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                        UIA_SelectionItemPatternId,
                    )
                {
                    if sel.Select().is_ok() {
                        return true;
                    }
                }
                if background_click_el(&item) {
                    return true;
                }
            }
        }
        false
    }

    /// 100% Zero-Mouse ComboBox selector for Gmail's forwarding target dropdown.
    /// Explicitly excludes "Remove <email>" / "Hapus <email>" entries.
    unsafe fn select_forward_target_dropdown(
        root: &IUIAutomationElement,
        conds: &FwdUiaConds,
        target_email_lc: &str,
    ) -> bool {
        if target_email_lc.is_empty() {
            return false;
        }
        let Ok(combos) = root.FindAll(TreeScope_Descendants, &conds.combo_box) else {
            return false;
        };
        let Ok(cnt) = combos.Length() else {
            return false;
        };
        for i in 0..cnt.min(30) {
            let Ok(cb) = combos.GetElement(i) else {
                continue;
            };
            if !cb.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(false) {
                continue;
            }
            let cur_val = cb
                .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .ok()
                .and_then(|vp| vp.CurrentValue().ok())
                .map(|b| norm(b.to_string().trim()))
                .unwrap_or_default();
            let mut has_target_item = false;
            if let Ok(items) = cb.FindAll(TreeScope_Descendants, &conds.list_item) {
                if let Ok(icnt) = items.Length() {
                    for j in 0..icnt.min(100) {
                        if let Ok(it) = items.GetElement(j) {
                            let nm = it
                                .CurrentName()
                                .map(|b| norm(b.to_string().trim()))
                                .unwrap_or_default();
                            if nm == target_email_lc {
                                has_target_item = true;
                                break;
                            }
                        }
                    }
                }
            }
            if !cur_val.contains('@') && !has_target_item {
                continue;
            }
            if cur_val == target_email_lc {
                return true;
            }
            if select_list_item_exact(&cb, conds, target_email_lc) {
                return true;
            }
            let ec_opt = cb
                .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                    UIA_ExpandCollapsePatternId,
                )
                .ok();
            let mut expanded_here = false;
            if let Some(ref ec) = ec_opt {
                if matches!(ec.CurrentExpandCollapseState(), Ok(s) if s == ExpandCollapseState_Collapsed)
                {
                    if ec.Expand().is_ok() {
                        expanded_here = true;
                        thread::sleep(Duration::from_millis(250));
                    }
                }
            }
            let mut selected = select_list_item_exact(&cb, conds, target_email_lc);
            if !selected {
                selected = select_list_item_exact(root, conds, target_email_lc);
            }
            if expanded_here {
                if let Some(ref ec) = ec_opt {
                    if matches!(ec.CurrentExpandCollapseState(), Ok(s) if s == ExpandCollapseState_Expanded)
                    {
                        let _ = ec.Collapse();
                    }
                }
            }
            if selected {
                return true;
            }
        }
        false
    }

    unsafe fn background_click_tab(
        root: &IUIAutomationElement,
        conds: &FwdUiaConds,
        needles_lc: &[&str],
    ) -> bool {
        for cond in [&conds.tab_item, &conds.link] {
            let Ok(els) = root.FindAll(TreeScope_Descendants, cond) else {
                continue;
            };
            let Ok(cnt) = els.Length() else {
                continue;
            };
            for i in 0..cnt.min(80) {
                let Ok(el) = els.GetElement(i) else {
                    continue;
                };
                if !el.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(false) {
                    continue;
                }
                let Ok(name) = el.CurrentName() else {
                    continue;
                };
                let nm = norm(name.to_string().trim());
                if needles_lc.iter().any(|&n| nm == n || nm.contains(n)) {
                    if let Ok(sel) = el.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                        UIA_SelectionItemPatternId,
                    ) {
                        if sel.Select().is_ok() {
                            return true;
                        }
                    }
                    if background_click_el(&el) {
                        return true;
                    }
                }
            }
        }
        false
    }

    unsafe fn is_button_enabled_exact(
        root: &IUIAutomationElement,
        conds: &FwdUiaConds,
        targets: &[&str],
    ) -> bool {
        let Ok(els) = root.FindAll(TreeScope_Descendants, &conds.button) else {
            return false;
        };
        let Ok(cnt) = els.Length() else {
            return false;
        };
        for i in 0..cnt.min(140) {
            let Ok(el) = els.GetElement(i) else {
                continue;
            };
            let Ok(name) = el.CurrentName() else {
                continue;
            };
            let nm = norm(name.to_string().trim());
            if targets.iter().any(|&t| nm == t) {
                return el.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(false);
            }
        }
        false
    }

    unsafe fn find_best_doc(
        win: &IUIAutomationElement,
        conds: &FwdUiaConds,
    ) -> Option<(IUIAutomationElement, String)> {
        let docs = win.FindAll(TreeScope_Descendants, &conds.doc).ok()?;
        let cnt = docs.Length().ok()?;
        let mut best: Option<(i32, IUIAutomationElement, String)> = None;
        for i in 0..cnt.min(16) {
            let Ok(d) = docs.GetElement(i) else {
                continue;
            };
            let url = d
                .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .ok()
                .and_then(|vp| vp.CurrentValue().ok())
                .map(|b| b.to_string())
                .unwrap_or_default();
            let url_lc = url.trim().to_lowercase();
            let name_lc = d
                .CurrentName()
                .map(|b| norm(&b.to_string()))
                .unwrap_or_default();
            let mut score = 0i32;
            if url_lc.contains("mail.google.com")
                || url_lc.contains("mail-settings.google.com")
                || url_lc.contains("accounts.google.com")
            {
                score += 100;
            }
            if url_lc.starts_with("https://") || url_lc.starts_with("http://") {
                score += 40;
            }
            if name_lc.contains("gmail")
                || name_lc.contains("forwarding")
                || name_lc.contains("penerusan")
                || name_lc.contains("verify")
                || name_lc.contains("sign in")
            {
                score += 30;
            }
            if let Ok(r) = d.CurrentBoundingRectangle() {
                if (r.right - r.left) >= 240 && (r.bottom - r.top) >= 160 {
                    score += 20;
                }
            }
            if url_lc.starts_with("chrome://") || url_lc.starts_with("about:") {
                score -= 80;
            }
            if best.as_ref().map(|(s, _, _)| score > *s).unwrap_or(true) {
                best = Some((score, d, url));
            }
        }
        best.map(|(_, d, u)| (d, u))
    }

    unsafe fn read_url(win: &IUIAutomationElement, doc_url: &str, conds: &FwdUiaConds) -> String {
        let low = doc_url.trim().to_lowercase();
        if low.starts_with("http://") || low.starts_with("https://") || low.contains(".google.com") {
            return doc_url.trim().to_string();
        }
        if let Ok(edits) = win.FindAll(TreeScope_Descendants, &conds.edit) {
            if let Ok(cnt) = edits.Length() {
                for i in 0..cnt.min(24) {
                    let Ok(ed) = edits.GetElement(i) else {
                        continue;
                    };
                    let name_lc = ed
                        .CurrentName()
                        .map(|b| norm(&b.to_string()))
                        .unwrap_or_default();
                    if !is_address_bar(&name_lc) {
                        continue;
                    }
                    if let Ok(vp) =
                        ed.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                    {
                        if let Ok(v) = vp.CurrentValue() {
                            let s = v.to_string().trim().to_string();
                            if !s.is_empty() {
                                return s;
                            }
                        }
                    }
                }
            }
        }
        doc_url.trim().to_string()
    }

    unsafe fn read_root_text(root: &IUIAutomationElement, conds: &FwdUiaConds) -> String {
        let mut parts = Vec::new();
        for cond in [&conds.text, &conds.button, &conds.radio, &conds.link] {
            if let Ok(els) = root.FindAll(TreeScope_Descendants, cond) {
                if let Ok(cnt) = els.Length() {
                    for i in 0..cnt.min(160) {
                        if let Ok(el) = els.GetElement(i) {
                            if let Ok(name) = el.CurrentName() {
                                let s = name.to_string();
                                if !s.trim().is_empty() {
                                    parts.push(s);
                                }
                            }
                        }
                    }
                }
            }
        }
        norm(&parts.join("\n"))
    }

    unsafe fn find_edit(
        root: &IUIAutomationElement,
        conds: &FwdUiaConds,
        want_pw: bool,
        preferred: &[&str],
        require_match: bool,
    ) -> Option<IUIAutomationElement> {
        for cond in [&conds.edit, &conds.combo_box] {
            let Ok(els) = root.FindAll(TreeScope_Descendants, cond) else {
                continue;
            };
            let Ok(cnt) = els.Length() else {
                continue;
            };
            let mut fallback = None;
            for i in 0..cnt.min(60) {
                let Ok(ed) = els.GetElement(i) else {
                    continue;
                };
                if !ed.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(false) {
                    continue;
                }
                let is_pw = ed.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false);
                let name = ed
                    .CurrentName()
                    .map(|b| norm(&b.to_string()))
                    .unwrap_or_default();
                if is_address_bar(&name) || is_search_box(&name) {
                    continue;
                }
                if want_pw {
                    if is_pw || name.contains("password") || name.contains("sandi") {
                        return Some(ed);
                    }
                    continue;
                }
                if is_pw {
                    continue;
                }
                if preferred.iter().any(|&kw| name.contains(kw)) {
                    return Some(ed);
                }
                if !require_match && fallback.is_none() {
                    fallback = Some(ed);
                }
            }
            if let Some(fb) = fallback {
                return Some(fb);
            }
        }
        None
    }

    unsafe fn find_last_enabled_text_edit(
        root: &IUIAutomationElement,
        conds: &FwdUiaConds,
    ) -> Option<IUIAutomationElement> {
        let els = root.FindAll(TreeScope_Descendants, &conds.edit).ok()?;
        let cnt = els.Length().ok()?;
        let mut last: Option<IUIAutomationElement> = None;
        for i in 0..cnt.min(40) {
            let Ok(ed) = els.GetElement(i) else {
                continue;
            };
            if !ed.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(false) {
                continue;
            }
            if ed.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false) {
                continue;
            }
            let name = ed
                .CurrentName()
                .map(|b| norm(&b.to_string()))
                .unwrap_or_default();
            if is_address_bar(&name) || is_search_box(&name) {
                continue;
            }
            last = Some(ed);
        }
        last
    }

    unsafe fn find_edit_near_button(
        root: &IUIAutomationElement,
        conds: &FwdUiaConds,
        btn_names_lc: &[&str],
    ) -> Option<IUIAutomationElement> {
        let btns = root.FindAll(TreeScope_Descendants, &conds.button).ok()?;
        let bcnt = btns.Length().ok()?;
        let mut target_rect: Option<RECT> = None;
        for i in 0..bcnt.min(140) {
            let Ok(b) = btns.GetElement(i) else {
                continue;
            };
            let nm = b
                .CurrentName()
                .map(|x| norm(x.to_string().trim()))
                .unwrap_or_default();
            if btn_names_lc.iter().any(|&t| nm == t) {
                target_rect = b.CurrentBoundingRectangle().ok();
                break;
            }
        }
        let br = target_rect?;
        let b_cy = (br.top + br.bottom) / 2;

        let edits = root.FindAll(TreeScope_Descendants, &conds.edit).ok()?;
        let ecnt = edits.Length().ok()?;
        let mut best: Option<(i32, IUIAutomationElement)> = None;
        for i in 0..ecnt.min(40) {
            let Ok(ed) = edits.GetElement(i) else {
                continue;
            };
            if !ed.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(false) {
                continue;
            }
            if ed.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false) {
                continue;
            }
            let name = ed
                .CurrentName()
                .map(|b| norm(&b.to_string()))
                .unwrap_or_default();
            if is_address_bar(&name) || is_search_box(&name) {
                continue;
            }
            let Ok(er) = ed.CurrentBoundingRectangle() else {
                continue;
            };
            let e_cy = (er.top + er.bottom) / 2;
            let dy = (e_cy - b_cy).abs();
            if dy <= 55 {
                if best.as_ref().map(|(d, _)| dy < *d).unwrap_or(true) {
                    best = Some((dy, ed));
                }
            }
        }
        best.map(|(_, ed)| ed)
    }

    unsafe fn find_forward_radio_element(
        root: &IUIAutomationElement,
        conds: &FwdUiaConds,
        target_email_lc: &str,
    ) -> Option<IUIAutomationElement> {
        let radios = root.FindAll(TreeScope_Descendants, &conds.radio).ok()?;
        let cnt = radios.Length().ok()?;

        // Pass 1: named radio match
        let mut disable_rect: Option<RECT> = None;
        for i in 0..cnt.min(50) {
            let Ok(el) = radios.GetElement(i) else {
                continue;
            };
            let nm = el
                .CurrentName()
                .map(|b| norm(&b.to_string()))
                .unwrap_or_default();
            if nm.contains("forward a copy of incoming mail")
                || nm.contains("teruskan salinan email masuk")
                || (!target_email_lc.is_empty() && nm.contains(target_email_lc))
            {
                return Some(el);
            }
            if disable_rect.is_none()
                && (nm.contains("disable forwarding") || nm.contains("nonaktifkan penerusan"))
            {
                disable_rect = el.CurrentBoundingRectangle().ok();
            }
        }

        // Pass 2: unnamed Gmail radio directly below "Disable forwarding" (e.g. id=":2o" with name="")
        if let Some(dis_rect) = disable_rect {
            let mut best: Option<(i32, IUIAutomationElement)> = None;
            for i in 0..cnt.min(50) {
                let Ok(el) = radios.GetElement(i) else {
                    continue;
                };
                let nm = el
                    .CurrentName()
                    .map(|b| norm(&b.to_string()))
                    .unwrap_or_default();
                if nm.contains("pop")
                    || nm.contains("imap")
                    || nm.contains("disable")
                    || nm.contains("nonaktif")
                {
                    continue;
                }
                let Ok(r) = el.CurrentBoundingRectangle() else {
                    continue;
                };
                let dy = r.top - dis_rect.top;
                let dx = (r.left - dis_rect.left).abs();
                if (8..=65).contains(&dy) && dx <= 35 {
                    if best.as_ref().map(|(d, _)| dy < *d).unwrap_or(true) {
                        best = Some((dy, el));
                    }
                }
            }
            if let Some((_, el)) = best {
                return Some(el);
            }
        }

        None
    }

    unsafe fn find_inline_forward_edit(
        root: &IUIAutomationElement,
        conds: &FwdUiaConds,
        radio_el: &IUIAutomationElement,
    ) -> Option<IUIAutomationElement> {
        let r_rect = radio_el.CurrentBoundingRectangle().ok()?;
        let radio_cy = (r_rect.top + r_rect.bottom) / 2;
        let radio_left = r_rect.left;

        let edits = root.FindAll(TreeScope_Descendants, &conds.edit).ok()?;
        let cnt = edits.Length().ok()?;
        let mut best: Option<(i32, IUIAutomationElement)> = None;
        for i in 0..cnt.min(40) {
            let Ok(ed) = edits.GetElement(i) else {
                continue;
            };
            if !ed.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(false) {
                continue;
            }
            if ed.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false) {
                continue;
            }
            let name = ed
                .CurrentName()
                .map(|b| norm(&b.to_string()))
                .unwrap_or_default();
            if is_address_bar(&name) || is_search_box(&name) {
                continue;
            }
            let Ok(e_rect) = ed.CurrentBoundingRectangle() else {
                continue;
            };
            let w = e_rect.right - e_rect.left;
            let h = e_rect.bottom - e_rect.top;
            if w < 40 || h < 12 {
                continue;
            }
            let ed_cy = (e_rect.top + e_rect.bottom) / 2;
            let dy = (ed_cy - radio_cy).abs();
            if dy <= 60 && e_rect.left >= radio_left - 20 {
                if best.as_ref().map(|(d, _)| dy < *d).unwrap_or(true) {
                    best = Some((dy, ed));
                }
            }
        }
        best.map(|(_, ed)| ed)
    }

    unsafe fn count_uia_elements(root: &IUIAutomationElement, cond: &IUIAutomationCondition) -> i32 {
        root.FindAll(TreeScope_Descendants, cond)
            .ok()
            .and_then(|els| els.Length().ok())
            .unwrap_or(0)
    }

    fn spawn_profile_url(params: &ForwarderJobParams, url: &str) -> Result<(), String> {
        if params.is_custom {
            spawn_custom_profile(
                &params.chrome_exe,
                &params.custom_user_data_dir,
                false,
                &params.extra_launch_args,
                url,
            )
        } else {
            spawn_standard_profile(
                &params.chrome_exe,
                &params.user_data_override,
                &params.directory,
                false,
                &params.extra_launch_args,
                url,
            )
        }
    }

    unsafe fn try_click_confirm_popup(
        uia: &IUIAutomation,
        conds: &FwdUiaConds,
        target_email_lc: &str,
    ) -> bool {
        let wins = enum_chrome_hwnds();
        for (h, title) in wins {
            let t_lc = norm(&title);
            let win_el = match uia.ElementFromHandle(HWND(h as *mut core::ffi::c_void)) {
                Ok(w) => w,
                Err(_) => continue,
            };
            let txt = read_root_text(&win_el, conds);
            let is_confirm_win = t_lc.contains("confirm forwarding")
                || t_lc.contains("konfirmasi penerusan")
                || txt.contains("forwarding mail to")
                || txt.contains("meneruskan email ke")
                || txt.contains("confirm forwarding address")
                || txt.contains("konfirmasi alamat penerusan")
                || (!target_email_lc.is_empty()
                    && txt.contains(target_email_lc)
                    && (txt.contains("proceed") || txt.contains("lanjutkan")));
            if !is_confirm_win {
                continue;
            }
            if background_click_button(
                &win_el,
                conds,
                &["proceed", "lanjutkan", "confirm", "konfirmasi"],
            ) {
                return true;
            }
        }
        false
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn handle_reauth_popups(
        uia: &IUIAutomation,
        conds: &FwdUiaConds,
        mgr: &Arc<ForwarderState>,
        job_id: &str,
        target_hwnd: isize,
        before_hwnds: &HashSet<isize>,
        source_email_lc: &str,
        creds_opt: Option<&AutoLoginCredentials>,
        last_totp_at: &mut Instant,
        last_pw_at: &mut Instant,
        last_email_at: &mut Instant,
        last_switch_at: &mut Instant,
    ) -> bool {
        let wins = enum_chrome_hwnds();
        for (h, title) in wins {
            let Ok(win_el) = uia.ElementFromHandle(HWND(h as *mut core::ffi::c_void)) else {
                continue;
            };
            let doc_pair = find_best_doc(&win_el, conds);
            let (doc_opt, raw_url) = match doc_pair {
                Some((d, u)) => (Some(d), u),
                None => (None, String::new()),
            };
            let popup_url = read_url(&win_el, &raw_url, conds).to_lowercase();
            if !popup_url.contains("accounts.google.com") {
                continue;
            }

            let root = doc_opt.as_ref().unwrap_or(&win_el);
            let t_lc = norm(&title);
            let p_txt = read_root_text(root, conds);
            let is_relevant = h == target_hwnd
                || !before_hwnds.contains(&h)
                || t_lc.contains("verify it's you")
                || t_lc.contains("verifikasi bahwa ini")
                || p_txt.contains("forwarding")
                || p_txt.contains("penerusan")
                || (!source_email_lc.is_empty() && p_txt.contains(source_email_lc));
            if !is_relevant {
                continue;
            }

            // Strict CAPTCHA handling: pause and never bypass
            if popup_url.contains("recaptcha")
                || popup_url.contains("captcha")
                || p_txt.contains("i'm not a robot")
                || p_txt.contains("saya bukan robot")
                || p_txt.contains("confirm you're not a robot")
                || p_txt.contains("konfirmasikan bahwa anda bukan robot")
            {
                mgr.update_job(
                    job_id,
                    "waiting_manual",
                    "CAPTCHA muncul di popup verifikasi — selesaikan manual di Chrome",
                );
                return true;
            }

            let Some(creds) = creds_opt else {
                mgr.update_job(
                    job_id,
                    "waiting_manual",
                    "Popup 'Verify it's you' terbuka — selesaikan Password/2FA manual di Chrome",
                );
                return true;
            };

            // 1. TOTP 2FA challenge
            let is_totp_page = popup_url.contains("/challenge/totp")
                || p_txt.contains("google authenticator")
                || p_txt.contains("enter code")
                || p_txt.contains("masukkan kode");
            if is_totp_page {
                if creds.totp_secret.trim().is_empty() {
                    mgr.update_job(
                        job_id,
                        "waiting_manual",
                        "Popup meminta kode 2FA — masukkan manual (atau isi 2FA di modal Forwarder)",
                    );
                    return true;
                }
                if last_totp_at.elapsed() >= Duration::from_secs(7) {
                    if let Some(ed) = find_edit(
                        root,
                        conds,
                        false,
                        &["enter code", "masukkan kode", "code", "kode", "pin", "digit", "authenticator"],
                        false,
                    ) {
                        if let Some((_c, rem)) = generate_totp_now(&creds.totp_secret) {
                            if rem <= 3 {
                                mgr.update_job(
                                    job_id,
                                    "running",
                                    "Menunggu kode 2FA TOTP periode berikutnya...",
                                );
                                thread::sleep(Duration::from_secs(rem + 1));
                            }
                            if let Some((fresh, _)) = generate_totp_now(&creds.totp_secret) {
                                if background_fill_input(&ed, &fresh, false) {
                                    thread::sleep(Duration::from_millis(280));
                                    let _ = background_click_button(
                                        root,
                                        conds,
                                        &["next", "berikutnya", "verify", "verifikasi"],
                                    );
                                    *last_totp_at = Instant::now();
                                    mgr.update_job(
                                        job_id,
                                        "running",
                                        "Kode 2FA TOTP diisi otomatis di popup 'Verify it's you' (tanpa mouse)...",
                                    );
                                }
                            }
                        }
                    }
                }
                return true;
            }

            // 2. Password challenge
            if popup_url.contains("/challenge/pwd")
                || find_edit(root, conds, true, &["password", "sandi"], true).is_some()
            {
                if !creds.password.trim().is_empty() && last_pw_at.elapsed() >= Duration::from_secs(7)
                {
                    if let Some(pw_ed) = find_edit(root, conds, true, &["password", "sandi"], true) {
                        if background_fill_input(&pw_ed, &creds.password, true) {
                            thread::sleep(Duration::from_millis(280));
                            let _ = background_click_button(
                                root,
                                conds,
                                &["next", "berikutnya", "continue", "lanjutkan"],
                            );
                            *last_pw_at = Instant::now();
                            mgr.update_job(
                                job_id,
                                "running",
                                "Password diisi otomatis di popup 'Verify it's you' (tanpa mouse)...",
                            );
                        }
                    }
                }
                return true;
            }

            // 3. Switch challenge to Authenticator app if available
            if !creds.totp_secret.trim().is_empty() && last_switch_at.elapsed() >= Duration::from_secs(4)
            {
                if background_click_contains(
                    root,
                    conds,
                    &[
                        "google authenticator",
                        "aplikasi authenticator",
                        "authenticator app",
                    ],
                ) {
                    *last_switch_at = Instant::now();
                    mgr.update_job(
                        job_id,
                        "running",
                        "Memilih verifikasi Google Authenticator di popup...",
                    );
                    return true;
                }
                if popup_url.contains("/challenge/")
                    && background_click_contains(
                        root,
                        conds,
                        &[
                            "more ways to verify",
                            "try another way",
                            "cara lain untuk memverifikasi",
                            "coba cara lain",
                        ],
                    )
                {
                    *last_switch_at = Instant::now();
                    mgr.update_job(
                        job_id,
                        "running",
                        "Mengklik 'More ways to verify' di popup...",
                    );
                    return true;
                }
            }

            // 4. Email step
            if !popup_url.contains("/challenge/")
                && !creds.email.trim().is_empty()
                && last_email_at.elapsed() >= Duration::from_secs(6)
            {
                if let Some(em_ed) =
                    find_edit(root, conds, false, &["email", "phone", "telepon"], true)
                {
                    if background_fill_input(&em_ed, &creds.email, false) {
                        thread::sleep(Duration::from_millis(250));
                        let _ = background_click_button(root, conds, &["next", "berikutnya"]);
                        *last_email_at = Instant::now();
                        mgr.update_job(
                            job_id,
                            "running",
                            "Email diisi otomatis di popup verifikasi (tanpa mouse)...",
                        );
                    }
                }
            }

            return true;
        }
        false
    }

    pub(super) fn run_forwarder_worker(
        mgr: Arc<ForwarderState>,
        job_id: String,
        params: ForwarderJobParams,
    ) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let Ok(uia) = (unsafe {
            CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
        }) else {
            mgr.update_job(&job_id, "failed", "Gagal inisialisasi Windows UI Automation");
            return;
        };
        let Ok(conds) = (unsafe { FwdUiaConds::new(&uia) }) else {
            mgr.update_job(&job_id, "failed", "Gagal membuat kondisi UIA");
            return;
        };

        mgr.logger.info(
            "forwarder",
            format!(
                "[{job_id}] Mulai forward {} (/u/{}) → {} (mode: zero-mouse, creds: {})",
                params.source_email,
                params.authuser,
                params.target_email,
                if params.creds.is_some() { "ada" } else { "kosong" }
            ),
        );
        let baseline_ids: HashSet<String> = mail_fetch_messages(
            &params.mail_base_url,
            &params.mail_api_key,
            &params.target_email,
            15,
        )
        .unwrap_or_default()
        .into_iter()
        .map(|m| m.id)
        .filter(|id| !id.is_empty())
        .collect();
        mgr.logger.info(
            "forwarder",
            format!(
                "[{job_id}] Snapshot inbox awal {}: {} pesan lama",
                params.target_email,
                baseline_ids.len()
            ),
        );

        let inbox_url = format!("https://mail.google.com/mail/u/{}/#inbox", params.authuser);
        let before_hwnds: HashSet<isize> = enum_chrome_hwnds().into_iter().map(|(h, _)| h).collect();

        let existing_hwnd = if params.is_custom {
            find_existing_custom_profile_hwnd(&params.custom_user_data_dir)
        } else {
            find_existing_standard_profile_hwnd(
                &params.real_udd,
                &params.directory,
                &params.custom_udds,
            )
        };

        let target_hwnd = {
            let _gate = mgr.launch_gate.lock().unwrap_or_else(|e| e.into_inner());
            if let Err(err) = spawn_profile_url(&params, &inbox_url) {
                mgr.update_job(&job_id, "failed", err);
                return;
            }
            if let Some(h) = existing_hwnd {
                mgr.logger.info(
                    "forwarder",
                    format!("[{job_id}] Menggunakan jendela Chrome aktif (HWND {h})"),
                );
                h
            } else {
                let start = Instant::now();
                let mut picked = None;
                while start.elapsed() < Duration::from_secs(18) {
                    if mgr.is_cancelled(&job_id) {
                        return;
                    }
                    let wins = enum_chrome_hwnds();
                    if let Some((h, _)) = wins.into_iter().find(|(h, _)| !before_hwnds.contains(h)) {
                        picked = Some(h);
                        break;
                    }
                    thread::sleep(Duration::from_millis(200));
                }
                match picked {
                    Some(h) => {
                        mgr.logger.info(
                            "forwarder",
                            format!("[{job_id}] Jendela Chrome baru terdeteksi (HWND {h})"),
                        );
                        h
                    }
                    None => {
                        mgr.update_job(&job_id, "failed", "Jendela Chrome tidak terdeteksi");
                        return;
                    }
                }
            }
        };

        let source_email_lc = params.source_email.trim().to_lowercase();
        let target_email_lc = params.target_email.trim().to_lowercase();
        let started = Instant::now();
        let max_wait = Duration::from_secs(240);

        let mut clicked_gear = false;
        let mut clicked_see_all = false;
        let mut clicked_fwd_tab = false;
        let mut last_gear_click = Instant::now() - Duration::from_secs(10);
        let mut clicked_add_btn = false;
        let mut bounced_via_inbox = false;
        let mut entered_target_email = false;
        let mut clicked_proceed_popup = false;
        let mut entered_code = false;
        let mut navigated_confirm_link = false;
        let mut selected_forward_radio = false;
        let mut selected_target_dropdown = false;
        let mut last_poll = Instant::now() - Duration::from_secs(10);
        let mut last_diag = Instant::now() - Duration::from_secs(12);
        let mut last_otp = String::new();
        let mut last_link = String::new();
        let mut last_totp_at = Instant::now() - Duration::from_secs(20);
        let mut last_pw_at = Instant::now() - Duration::from_secs(20);
        let mut last_email_at = Instant::now() - Duration::from_secs(20);
        let mut last_switch_at = Instant::now() - Duration::from_secs(20);

        mgr.update_job(
            &job_id,
            "running",
            "Menunggu Gmail Inbox terbuka (mode tanpa mouse)...",
        );
        thread::sleep(Duration::from_millis(2500));

        while started.elapsed() < max_wait {
            if mgr.is_cancelled(&job_id) {
                return;
            }
            if !unsafe { IsWindow(Some(HWND(target_hwnd as *mut core::ffi::c_void))).as_bool() } {
                mgr.update_job(&job_id, "failed", "Jendela Chrome ditutup sebelum selesai");
                return;
            }

            // Priority #0: Multi-window "Verify it's you" popup handler (2FA TOTP / Password)
            if unsafe {
                handle_reauth_popups(
                    &uia,
                    &conds,
                    &mgr,
                    &job_id,
                    target_hwnd,
                    &before_hwnds,
                    &source_email_lc,
                    params.creds.as_ref(),
                    &mut last_totp_at,
                    &mut last_pw_at,
                    &mut last_email_at,
                    &mut last_switch_at,
                )
            } {
                thread::sleep(Duration::from_millis(1400));
                continue;
            }

            // Priority #1: Separate confirmation popup window ("Proceed" / "Lanjutkan")
            if entered_target_email && !clicked_proceed_popup {
                if unsafe { try_click_confirm_popup(&uia, &conds, &target_email_lc) } {
                    clicked_proceed_popup = true;
                    mgr.update_job(
                        &job_id,
                        "waiting_otp",
                        "Konfirmasi popup diklik — menunggu OTP / link dari mail.devcurl.me...",
                    );
                    thread::sleep(Duration::from_millis(1600));
                    continue;
                }
            }

            let Ok(win) = (unsafe {
                uia.ElementFromHandle(HWND(target_hwnd as *mut core::ffi::c_void))
            }) else {
                thread::sleep(Duration::from_millis(700));
                continue;
            };

            let doc_pair = unsafe { find_best_doc(&win, &conds) };
            let (doc_opt, raw_url) = match doc_pair {
                Some((d, u)) => (Some(d), u),
                None => (None, String::new()),
            };
            let cur_url = unsafe { read_url(&win, &raw_url, &conds) }.to_lowercase();
            let root = doc_opt.as_ref().unwrap_or(&win);
            let page_text = unsafe { read_root_text(root, &conds) };

            // Strict CAPTCHA handling
            if cur_url.contains("recaptcha")
                || cur_url.contains("captcha")
                || page_text.contains("i'm not a robot")
                || page_text.contains("saya bukan robot")
                || page_text.contains("confirm you're not a robot")
                || page_text.contains("konfirmasikan bahwa anda bukan robot")
            {
                mgr.update_job(
                    &job_id,
                    "waiting_manual",
                    "CAPTCHA terdeteksi — selesaikan manual di Chrome, forwarder lanjut otomatis",
                );
                thread::sleep(Duration::from_millis(1500));
                continue;
            }

            // 2. Verification link confirmation page (current window or another Chrome window)
            if navigated_confirm_link {
                let mut vf_status =
                    unsafe { handle_vf_confirm_page(root, &conds, &cur_url, &page_text) };
                if vf_status.is_none() {
                    for (wh, _) in enum_chrome_hwnds() {
                        if wh == target_hwnd {
                            continue;
                        }
                        let Ok(other_win) = (unsafe {
                            uia.ElementFromHandle(HWND(wh as *mut core::ffi::c_void))
                        }) else {
                            continue;
                        };
                        let Some((other_doc, other_raw_url)) =
                            (unsafe { find_best_doc(&other_win, &conds) })
                        else {
                            continue;
                        };
                        let other_url =
                            unsafe { read_url(&other_win, &other_raw_url, &conds) }.to_lowercase();
                        if !other_url.contains("mail-settings.google.com")
                            && !other_url.contains("vf-")
                        {
                            continue;
                        }
                        let other_text = unsafe { read_root_text(&other_doc, &conds) };
                        vf_status = unsafe {
                            handle_vf_confirm_page(&other_doc, &conds, &other_url, &other_text)
                        };
                        if vf_status.is_some() {
                            break;
                        }
                    }
                }
                if vf_status == Some(true) {
                    mgr.update_job(
                        &job_id,
                        "running",
                        "Link konfirmasi disetujui — kembali ke Gmail...",
                    );
                    thread::sleep(Duration::from_millis(2000));
                    clicked_gear = false;
                    clicked_see_all = false;
                    clicked_fwd_tab = false;
                    navigated_confirm_link = false;
                    entered_code = true;
                    let _ = spawn_profile_url(&params, &inbox_url);
                    thread::sleep(Duration::from_millis(3200));
                    continue;
                }
            }

            // 4. Dismiss confirmation sent alert ("OK" / "Oke")
            if (page_text.contains("confirmation code has been sent")
                || page_text.contains("kode konfirmasi telah dikirim")
                || page_text.contains("confirmation link has been sent"))
                && unsafe { background_click_button(root, &conds, &["ok", "oke"]) }
            {
                clicked_proceed_popup = true;
                mgr.update_job(
                    &job_id,
                    "waiting_otp",
                    "Kode konfirmasi dikirim Google — mengambil OTP / link dari mail.devcurl.me...",
                );
                thread::sleep(Duration::from_millis(1400));
                continue;
            }

            // 4.5. Golden flow zero-mouse: #inbox -> Expand Gear "Settings" -> Invoke "See all settings" -> Select tab "Forwarding and POP/IMAP"
            if cur_url.contains("mail.google.com") && !navigated_confirm_link {
                if !cur_url.contains("#settings") && (!entered_target_email || entered_code) {
                    if unsafe {
                        background_click_button(
                            root,
                            &conds,
                            &["see all settings", "lihat semua setelan"],
                        )
                    } {
                        clicked_see_all = true;
                        mgr.update_job(&job_id, "running", "Membuka 'See all settings' (tanpa mouse)...");
                        thread::sleep(Duration::from_millis(2200));
                        continue;
                    }
                    if (!clicked_gear || last_gear_click.elapsed() >= Duration::from_secs(4))
                        && unsafe {
                            background_click_button(root, &conds, &["settings", "setelan"])
                        }
                    {
                        clicked_gear = true;
                        last_gear_click = Instant::now();
                        mgr.update_job(&job_id, "running", "Membuka ikon Gear Settings (tanpa mouse)...");
                        thread::sleep(Duration::from_millis(1200));
                        continue;
                    }
                } else if cur_url.contains("#settings") && !cur_url.contains("#settings/fwdandpop") {
                    if unsafe {
                        background_click_tab(
                            root,
                            &conds,
                            &["forwarding and pop/imap", "penerusan dan pop/imap"],
                        )
                    } {
                        clicked_fwd_tab = true;
                        mgr.update_job(
                            &job_id,
                            "running",
                            "Membuka tab 'Forwarding and POP/IMAP' (tanpa mouse)...",
                        );
                        thread::sleep(Duration::from_millis(1800));
                        continue;
                    }
                }
            }

            // 5. Handle "Add a forwarding address" modal
            let is_add_dialog = page_text.contains("please enter a new forwarding email address")
                || page_text.contains("masukkan alamat email penerusan baru")
                || page_text.contains("enter a new forwarding email address")
                || page_text.contains("tambahkan alamat penerusan baru");
            if is_add_dialog && !entered_target_email {
                let ed_opt = unsafe {
                    find_last_enabled_text_edit(root, &conds).or_else(|| {
                        find_edit(
                            root,
                            &conds,
                            false,
                            &["forwarding", "penerusan", "email", "address", "alamat"],
                            false,
                        )
                    })
                };
                if let Some(ed) = ed_opt {
                    let existing_val = unsafe {
                        ed.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                            .ok()
                            .and_then(|vp| vp.CurrentValue().ok())
                            .map(|b| b.to_string().trim().to_lowercase())
                            .unwrap_or_default()
                    };
                    if existing_val != target_email_lc {
                        mgr.update_job(
                            &job_id,
                            "running",
                            format!("Mengisi alamat forward (tanpa mouse): {}...", params.target_email),
                        );
                        let _ = unsafe { background_fill_input(&ed, &params.target_email, false) };
                        thread::sleep(Duration::from_millis(400));
                    }
                    if unsafe { background_click_button(root, &conds, &["next", "berikutnya"]) } {
                        entered_target_email = true;
                        mgr.update_job(
                            &job_id,
                            "running",
                            "Klik Next → memantau popup 'Verify it's you' / 'Proceed'...",
                        );
                        thread::sleep(Duration::from_millis(1600));
                        continue;
                    }
                }
            }

            // 5.5. In-page confirmation prompt ("Proceed" / "Lanjutkan")
            if entered_target_email
                && !clicked_proceed_popup
                && (page_text.contains("forwarding mail to")
                    || page_text.contains("meneruskan email ke")
                    || page_text.contains("proceed"))
                && unsafe { background_click_button(root, &conds, &["proceed", "lanjutkan"]) }
            {
                clicked_proceed_popup = true;
                mgr.update_job(
                    &job_id,
                    "waiting_otp",
                    "Konfirmasi 'Proceed' diklik — menunggu OTP / link dari mail.devcurl.me...",
                );
                thread::sleep(Duration::from_millis(1600));
                continue;
            }

            // 6. Poll mail.devcurl.me when waiting for confirmation code/link
            let has_code_box = page_text.contains("confirmation code")
                || page_text.contains("kode konfirmasi")
                || page_text.contains("verify")
                || page_text.contains("verifikasi");
            if (clicked_proceed_popup || (entered_target_email && has_code_box))
                && !entered_code
                && !navigated_confirm_link
            {
                if (last_otp.is_empty() && last_link.is_empty())
                    && last_poll.elapsed() >= Duration::from_millis(2500)
                {
                    last_poll = Instant::now();
                    match find_new_confirm_message(
                        &params.mail_base_url,
                        &params.mail_api_key,
                        &params.target_email,
                        &params.source_email,
                        &baseline_ids,
                    ) {
                        Ok(Some(confirm)) => {
                            last_otp = confirm.code.clone();
                            last_link = confirm.link.clone();
                            mgr.logger.info(
                                "forwarder",
                                format!(
                                    "[{job_id}] Konfirmasi ditemukan: otp={} link={}",
                                    if last_otp.is_empty() { "(kosong)" } else { &last_otp },
                                    if last_link.is_empty() { "(kosong)" } else { "ada" }
                                ),
                            );
                            mgr.update_job_verification(&job_id, &last_otp, &last_link);
                            mgr.persist_forwarder_result(
                                &params.directory,
                                &params.source_email,
                                &params.target_email,
                                "pending_confirm",
                                &last_otp,
                                &last_link,
                                &params.share_token,
                            );
                            let msg = if !last_otp.is_empty() {
                                format!("OTP diterima: {last_otp} — memasukkan ke Gmail...")
                            } else {
                                "Link konfirmasi diterima — membuka link verifikasi...".to_string()
                            };
                            mgr.update_job(&job_id, "running", msg);
                        }
                        Ok(None) => {}
                        Err(e) => {
                            mgr.logger.warn(
                                "forwarder",
                                format!("[{job_id}] Gagal poll inbox {}: {e}", params.target_email),
                            );
                        }
                    }
                }

                if !last_otp.is_empty() {
                    let code_ed_opt = unsafe {
                        find_edit_near_button(root, &conds, &["verify", "verifikasi"]).or_else(
                            || {
                                find_edit(
                                    root,
                                    &conds,
                                    false,
                                    &["confirmation code", "kode konfirmasi", "code", "kode"],
                                    false,
                                )
                            },
                        )
                    };
                    if let Some(code_ed) = code_ed_opt {
                        let _ = unsafe { background_fill_input(&code_ed, &last_otp, false) };
                        thread::sleep(Duration::from_millis(350));
                        if unsafe {
                            background_click_button(root, &conds, &["verify", "verifikasi"])
                        } {
                            entered_code = true;
                            mgr.update_job(
                                &job_id,
                                "running",
                                format!("Kode {last_otp} diverifikasi — mengaktifkan penerusan..."),
                            );
                            thread::sleep(Duration::from_millis(2200));
                            continue;
                        }
                    }
                }

                if !last_link.is_empty() && last_otp.is_empty() {
                    if spawn_profile_url(&params, &last_link).is_ok() {
                        navigated_confirm_link = true;
                        mgr.update_job(
                            &job_id,
                            "running",
                            "Membuka link verifikasi forwarding (tanpa mouse)...",
                        );
                        thread::sleep(Duration::from_millis(2600));
                        continue;
                    }
                }
            }

            // 6.5. Recovery jika Gmail sempat merender inline glitch (:2p)
            if cur_url.contains("#settings/fwdandpop")
                && !is_add_dialog
                && !entered_target_email
                && !clicked_add_btn
                && !bounced_via_inbox
            {
                let has_add_btn = page_text.contains("add a forwarding address")
                    || page_text.contains("tambahkan alamat penerusan");
                if !has_add_btn {
                    let has_inline_glitch = unsafe {
                        find_forward_radio_element(root, &conds, &target_email_lc)
                            .and_then(|r| find_inline_forward_edit(root, &conds, &r))
                            .is_some()
                    };
                    if has_inline_glitch {
                        mgr.logger.info(
                            "forwarder",
                            format!(
                                "[{job_id}] Terdeteksi form inline glitch — navigasi ulang lewat #inbox..."
                            ),
                        );
                        bounced_via_inbox = true;
                        clicked_gear = false;
                        clicked_see_all = false;
                        clicked_fwd_tab = false;
                        let _ = spawn_profile_url(&params, &inbox_url);
                        thread::sleep(Duration::from_millis(3200));
                        continue;
                    }
                }
            }

            // 6.8. Already active banner check
            let banner_already_active = (page_text.contains("you are forwarding your email to")
                || page_text.contains("anda meneruskan email anda ke"))
                && !target_email_lc.is_empty()
                && page_text.contains(&target_email_lc);
            if banner_already_active
                && entered_code
                && !unsafe {
                    is_button_enabled_exact(root, &conds, &["save changes", "simpan perubahan"])
                }
            {
                mgr.persist_forwarder_result(
                    &params.directory,
                    &params.source_email,
                    &params.target_email,
                    "configured",
                    &last_otp,
                    &last_link,
                    &params.share_token,
                );
                mgr.update_job(
                    &job_id,
                    "success",
                    format!("Auto-forward aktif ke {}", params.target_email),
                );
                return;
            }

            // 7. Verified target email present -> select "Forward a copy" radio & click "Save Changes"
            let has_inline_glitch_edit = unsafe {
                find_forward_radio_element(root, &conds, &target_email_lc)
                    .and_then(|r| find_inline_forward_edit(root, &conds, &r))
                    .is_some()
            };
            let has_target_on_page =
                !target_email_lc.is_empty() && page_text.contains(&target_email_lc);
            let has_fwd_radio = page_text.contains("forward a copy of incoming mail")
                || page_text.contains("teruskan salinan email masuk")
                || page_text.contains("disable forwarding")
                || page_text.contains("nonaktifkan penerusan");
            if cur_url.contains("#settings/fwdandpop")
                && !is_add_dialog
                && (!has_code_box || entered_code)
                && !has_inline_glitch_edit
                && has_fwd_radio
                && (entered_code || (has_target_on_page && !clicked_add_btn))
            {
                if !selected_forward_radio {
                    if let Some(radio_el) =
                        unsafe { find_forward_radio_element(root, &conds, &target_email_lc) }
                    {
                        if unsafe { background_click_el(&radio_el) } {
                            selected_forward_radio = true;
                            mgr.update_job(
                                &job_id,
                                "running",
                                "Memilih opsi 'Teruskan salinan email masuk' (tanpa mouse)...",
                            );
                            thread::sleep(Duration::from_millis(600));
                        }
                    }
                }
                if selected_forward_radio && !selected_target_dropdown {
                    if unsafe { select_forward_target_dropdown(root, &conds, &target_email_lc) } {
                        selected_target_dropdown = true;
                        mgr.update_job(
                            &job_id,
                            "running",
                            format!("Memilih alamat tujuan {} di dropdown (tanpa mouse)...", params.target_email),
                        );
                        thread::sleep(Duration::from_millis(400));
                    } else {
                        // Single-address accounts may not render a <select> dropdown
                        selected_target_dropdown = true;
                    }
                }
                if selected_forward_radio {
                    if unsafe {
                        background_click_button(root, &conds, &["save changes", "simpan perubahan"])
                    } {
                        thread::sleep(Duration::from_millis(2200));
                        let after_text = unsafe { read_root_text(root, &conds) };
                        if after_text.contains("invalid forwarding address")
                            || after_text.contains("your preferences have not been saved")
                            || after_text.contains("alamat penerusan tidak valid")
                            || after_text.contains("preferensi anda belum disimpan")
                        {
                            let _ = unsafe { background_click_button(root, &conds, &["ok", "oke"]) };
                            mgr.update_job(
                                &job_id,
                                "failed",
                                "Gmail menolak: 'Invalid forwarding address. Your preferences have not been saved.'",
                            );
                            return;
                        }
                        mgr.persist_forwarder_result(
                            &params.directory,
                            &params.source_email,
                            &params.target_email,
                            "configured",
                            &last_otp,
                            &last_link,
                            &params.share_token,
                        );
                        mgr.update_job(
                            &job_id,
                            "success",
                            format!("Auto-forward aktif ke {}", params.target_email),
                        );
                        return;
                    }
                }
            }

            // 8. Click "Add a forwarding address"
            if cur_url.contains("#settings/fwdandpop")
                && !clicked_add_btn
                && !entered_target_email
                && !is_add_dialog
            {
                if unsafe {
                    background_click_button(
                        root,
                        &conds,
                        &["add a forwarding address", "tambahkan alamat penerusan"],
                    )
                } || unsafe {
                    background_click_contains(
                        root,
                        &conds,
                        &["add a forwarding address", "tambahkan alamat penerusan"],
                    )
                } {
                    clicked_add_btn = true;
                    mgr.update_job(
                        &job_id,
                        "running",
                        "Membuka dialog 'Add a forwarding address' (tanpa mouse)...",
                    );
                    thread::sleep(Duration::from_millis(1400));
                    continue;
                }
            }

            if last_diag.elapsed() >= Duration::from_secs(10) {
                last_diag = Instant::now();
                let btn_cnt = unsafe { count_uia_elements(root, &conds.button) };
                let edit_cnt = unsafe { count_uia_elements(root, &conds.edit) };
                let radio_cnt = unsafe { count_uia_elements(root, &conds.radio) };
                mgr.logger.info(
                    "forwarder",
                    format!(
                        "[{job_id}] Diag: url={} | btn={btn_cnt} edit={edit_cnt} radio={radio_cnt} | gear={clicked_gear} see_all={clicked_see_all} tab={clicked_fwd_tab} add={clicked_add_btn} email={entered_target_email} proceed={clicked_proceed_popup} code={entered_code}",
                        if cur_url.is_empty() { "(kosong)" } else { &cur_url }
                    ),
                );
            }

            thread::sleep(Duration::from_millis(850));
        }

        if !last_otp.is_empty() || !last_link.is_empty() {
            mgr.persist_forwarder_result(
                &params.directory,
                &params.source_email,
                &params.target_email,
                "pending_confirm",
                &last_otp,
                &last_link,
                &params.share_token,
            );
            mgr.update_job(
                &job_id,
                "waiting_manual",
                "OTP / link sudah diterima — silakan salin & selesaikan di jendela Gmail",
            );
        } else {
            mgr.update_job(
                &job_id,
                "failed",
                "Waktu habis sebelum proses forwarder selesai. Coba cek manual atau ulangi.",
            );
        }
    }
}

#[cfg(windows)]
fn run_forwarder_worker(
    mgr: Arc<ForwarderState>,
    job_id: String,
    params: ForwarderJobParams,
) {
    win_forwarder::run_forwarder_worker(mgr, job_id, params);
}

#[cfg(not(windows))]
fn run_forwarder_worker(
    mgr: Arc<ForwarderState>,
    job_id: String,
    params: ForwarderJobParams,
) {
    let baseline_ids: HashSet<String> = mail_fetch_messages(
        &params.mail_base_url,
        &params.mail_api_key,
        &params.target_email,
        15,
    )
    .unwrap_or_default()
    .into_iter()
    .map(|m| m.id)
    .filter(|id| !id.is_empty())
    .collect();

    let fwd_url = format!(
        "https://mail.google.com/mail/u/{}/#inbox",
        params.authuser
    );
    let spawn_res = if params.is_custom {
        spawn_custom_profile(
            &params.chrome_exe,
            &params.custom_user_data_dir,
            false,
            &params.extra_launch_args,
            &fwd_url,
        )
    } else {
        spawn_standard_profile(
            &params.chrome_exe,
            &params.user_data_override,
            &params.directory,
            false,
            &params.extra_launch_args,
            &fwd_url,
        )
    };
    if let Err(err) = spawn_res {
        mgr.update_job(&job_id, "failed", err);
        return;
    }

    mgr.update_job(
        &job_id,
        "waiting_otp",
        format!(
            "Chrome dibuka — tambah {} di Gmail, ChromeBox memantau OTP & link dari mail.devcurl.me...",
            params.target_email
        ),
    );

    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(180) {
        if mgr.is_cancelled(&job_id) {
            return;
        }
        match find_new_confirm_message(
            &params.mail_base_url,
            &params.mail_api_key,
            &params.target_email,
            &params.source_email,
            &baseline_ids,
        ) {
            Ok(Some(confirm)) => {
                mgr.update_job_verification(&job_id, &confirm.code, &confirm.link);
                mgr.persist_forwarder_result(
                    &params.directory,
                    &params.source_email,
                    &params.target_email,
                    "pending_confirm",
                    &confirm.code,
                    &confirm.link,
                    &params.share_token,
                );
                mgr.update_job(
                    &job_id,
                    "waiting_manual",
                    "OTP / link diterima! Klik Salin OTP atau Buka Link lalu klik Simpan Perubahan di Gmail.",
                );
                return;
            }
            Ok(None) => {}
            Err(e) => {
                mgr.logger.warn(
                    "forwarder",
                    format!("[{job_id}] Gagal poll inbox {}: {e}", params.target_email),
                );
            }
        }
        thread::sleep(Duration::from_millis(2500));
    }

    mgr.update_job(
        &job_id,
        "waiting_manual",
        "Belum ada email konfirmasi baru — klik Cek OTP di modal Forwarder setelah email terkirim.",
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_gmail_confirm_english() {
        let msg = MailMessage {
            id: "m1".to_string(),
            from_address: "forwarding-noreply@google.com".to_string(),
            subject: "(#123456789) Gmail Forwarding Confirmation - Receive Mail from demo@gmail.com"
                .to_string(),
            text: "demo@gmail.com has requested to automatically forward mail to your email address.\nConfirmation code: 123456789\nTo allow demo@gmail.com to automatically forward mail, click the link below:\nhttps://mail-settings.google.com/mail/vf-%5BANGjdJ-sample%5D-abc123\n".to_string(),
            ..Default::default()
        };
        let res = extract_gmail_forwarding_confirmation(&msg).expect("should parse EN confirm");
        assert_eq!(res.code, "123456789");
        assert_eq!(
            res.link,
            "https://mail-settings.google.com/mail/vf-%5BANGjdJ-sample%5D-abc123"
        );
    }

    #[test]
    fn test_extract_gmail_confirm_indonesian() {
        let msg = MailMessage {
            id: "m2".to_string(),
            from_address: "forwarding-noreply@google.com".to_string(),
            subject: "(#987654321) Konfirmasi Penerusan Gmail".to_string(),
            text: "Kode konfirmasi: 987654321\nKlik tautan berikut untuk mengonfirmasi:\nhttps://isolated.mail.google.com/mail/vf-abcXYZ-999\n".to_string(),
            ..Default::default()
        };
        let res = extract_gmail_forwarding_confirmation(&msg).expect("should parse ID confirm");
        assert_eq!(res.code, "987654321");
        assert_eq!(res.link, "https://isolated.mail.google.com/mail/vf-abcXYZ-999");
    }

    #[test]
    fn test_parse_mail_messages_and_domains_json() {
        let d_raw = r#"{"domains":["dropdeck.biz.id","example.com"]}"#;
        let domains = parse_domains_json(d_raw).expect("valid domains");
        assert_eq!(domains, vec!["dropdeck.biz.id", "example.com"]);

        let m_raw = r#"{
            "count": 1,
            "messages": [{
                "id": "uuid-1",
                "from": {"address": "forwarding-noreply@google.com", "name": "Gmail Team"},
                "subject": "Gmail Forwarding Confirmation",
                "received_at": "2026-12-20T10:00:00Z",
                "otp": "555666777",
                "verification_link": "https://mail-settings.google.com/mail/vf-test-1",
                "links": ["https://mail-settings.google.com/mail/vf-test-1"],
                "text": "Confirmation code: 555666777",
                "html": ""
            }]
        }"#;
        let msgs = parse_messages_json(m_raw).expect("valid messages");
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].otp, "555666777");
        let parsed = extract_gmail_forwarding_confirmation(&msgs[0]).expect("should match");
        assert_eq!(parsed.code, "555666777");
    }

    #[test]
    fn test_encode_inbox_address_path_preserves_at() {
        assert_eq!(
            encode_inbox_address_path("ryandiaz@dropdeck.biz.id"),
            "ryandiaz@dropdeck.biz.id"
        );
        assert_eq!(
            encode_inbox_address_path("user+tag@example.com"),
            "user+tag@example.com"
        );
        assert_eq!(
            encode_inbox_address_path("a b?c#d%e@example.com"),
            "a%20b%3Fc%23d%25e@example.com"
        );
    }

    #[test]
    fn test_extract_gmail_forwarding_link_only_real_format() {
        let vf_url = "https://mail-settings.google.com/mail/vf-%5BANGjdJ8iuIegHwCTZ4T_FUbYvbnBWaHmnbZHzzk24yQEI2mBuGK4ycQDVBvygZKYC4FmPyQ02SdRLlx4q5jvbpI9IhUmE6d5R9o_F8iv6g%5D-eDNqn_RD5T04AKB13shrrTf5Cyw";
        let uf_url = "https://mail-settings.google.com/mail/uf-%5BANGjdJ9JcWwLTaMNS031sGNZ5utdbNQ0yI3KHFq2ReEbeaL7ixo6MF12uqwLwzmddRuIZ-l8BTGcaFxeF6AQ5-9udzqFDY9dXuNajBkLSA%5D-eDNqn_RD5T04AKB13shrrTf5Cyw";
        let msg = MailMessage {
            id: "a1f90eb1-1a8d-4480-baff-5529dda52833".to_string(),
            from_address: "forwarding-noreply@google.com".to_string(),
            from_name: "Gmail Team".to_string(),
            subject: "(Gmail Forwarding Confirmation - Receive Mail from oh293919@gmail.com".to_string(),
            otp: String::new(),
            verification_link: String::new(),
            links: Vec::new(),
            text: format!(
                "oh293919@gmail.com has requested to automatically forward mail to your email\r\naddress ryandiaz@dropdeck.biz.id.\r\n\r\nTo allow oh293919@gmail.com to automatically forward mail to your address,\r\nplease click the link below to confirm the request:\r\n\r\n{vf_url}\r\n\r\nIf you accidentally clicked the link, click this link to cancel this verification:\r\n{uf_url}\r\n"
            ),
            html: String::new(),
            received_at: "2026-12-20T16:22:57.303Z".to_string(),
        };
        let res = extract_gmail_forwarding_confirmation(&msg).expect("should parse link-only email");
        assert!(res.code.is_empty(), "expected empty OTP code for link-only email");
        assert_eq!(res.link, vf_url);
        assert!(!res.link.contains("/uf-"));
    }

    #[cfg(windows)]
    #[test]
    #[ignore]
    fn test_live_gmail_fwd_uia_finder() {
        use windows::core::BOOL;
        use windows::Win32::Foundation::{HWND, LPARAM};
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
        };
        use windows::Win32::UI::Accessibility::{
            CUIAutomation, IUIAutomation, IUIAutomationValuePattern, TreeScope_Descendants,
            UIA_ButtonControlTypeId, UIA_ControlTypePropertyId, UIA_DocumentControlTypeId,
            UIA_EditControlTypeId, UIA_RadioButtonControlTypeId, UIA_ValuePatternId,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetClassNameW, GetWindowTextW, IsWindowVisible,
        };

        unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            if !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            let mut cls = [0u16; 64];
            let clen = GetClassNameW(hwnd, &mut cls);
            if clen <= 0 || String::from_utf16_lossy(&cls[..clen as usize]) != "Chrome_WidgetWin_1" {
                return BOOL(1);
            }
            let mut title = [0u16; 256];
            let tlen = GetWindowTextW(hwnd, &mut title);
            let t = if tlen > 0 {
                String::from_utf16_lossy(&title[..tlen as usize])
            } else {
                String::new()
            };
            let out = &mut *(lparam.0 as *mut Vec<(isize, String)>);
            out.push((hwnd.0 as isize, t));
            BOOL(1)
        }

        let mut wins: Vec<(isize, String)> = Vec::new();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let _ = EnumWindows(Some(cb), LPARAM(&mut wins as *mut _ as isize));
        }

        let uia = unsafe {
            CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
        }
        .expect("UIA init");
        let conds = unsafe {
            let v_doc = windows::Win32::System::Variant::VARIANT::from(UIA_DocumentControlTypeId.0);
            let v_edit = windows::Win32::System::Variant::VARIANT::from(UIA_EditControlTypeId.0);
            let v_btn = windows::Win32::System::Variant::VARIANT::from(UIA_ButtonControlTypeId.0);
            let v_radio = windows::Win32::System::Variant::VARIANT::from(UIA_RadioButtonControlTypeId.0);
            (
                uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &v_doc).unwrap(),
                uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &v_edit).unwrap(),
                uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &v_btn).unwrap(),
                uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &v_radio).unwrap(),
            )
        };
        let mut found_gmail = false;
        for (h, t) in wins {
            if !t.to_lowercase().contains("gmail") || !t.to_lowercase().contains("google chrome") {
                continue;
            }
            let Ok(win) = (unsafe { uia.ElementFromHandle(HWND(h as *mut _)) }) else {
                continue;
            };
            let Ok(docs) = (unsafe { win.FindAll(TreeScope_Descendants, &conds.0) }) else {
                continue;
            };
            let dcnt = unsafe { docs.Length().unwrap_or(0) };
            for i in 0..dcnt {
                let Ok(doc) = (unsafe { docs.GetElement(i) }) else {
                    continue;
                };
                let url = unsafe {
                    doc.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                        .ok()
                        .and_then(|vp| vp.CurrentValue().ok())
                        .map(|b| b.to_string())
                        .unwrap_or_default()
                };
                if !url.contains("fwdandpop") {
                    continue;
                }
                found_gmail = true;
                println!("LIVE_GMAIL_URL={url}");
                let rcnt = unsafe {
                    doc.FindAll(TreeScope_Descendants, &conds.3)
                        .ok()
                        .and_then(|a| a.Length().ok())
                        .unwrap_or(0)
                };
                let ecnt = unsafe {
                    doc.FindAll(TreeScope_Descendants, &conds.1)
                        .ok()
                        .and_then(|a| a.Length().ok())
                        .unwrap_or(0)
                };
                let bcnt = unsafe {
                    doc.FindAll(TreeScope_Descendants, &conds.2)
                        .ok()
                        .and_then(|a| a.Length().ok())
                        .unwrap_or(0)
                };
                println!("COUNTS radio={rcnt} edit={ecnt} button={bcnt}");
                let mut dis_rect = None;
                let mut target_radio_rect = None;
                if let Ok(radios) = unsafe { doc.FindAll(TreeScope_Descendants, &conds.3) } {
                    for ri in 0..rcnt {
                        if let Ok(el) = unsafe { radios.GetElement(ri) } {
                            let nm = unsafe { el.CurrentName().map(|b| b.to_string()).unwrap_or_default() };
                            let aid = unsafe { el.CurrentAutomationId().map(|b| b.to_string()).unwrap_or_default() };
                            let r = unsafe { el.CurrentBoundingRectangle().unwrap_or_default() };
                            if nm.to_lowercase().contains("disable forwarding") {
                                dis_rect = Some(r);
                                println!("FOUND_DISABLE aid={aid} rect={},{}", r.left, r.top);
                            } else if let Some(dr) = dis_rect {
                                let dy = r.top - dr.top;
                                let dx = (r.left - dr.left).abs();
                                if (8..=65).contains(&dy) && dx <= 35 {
                                    target_radio_rect = Some(r);
                                    println!("FOUND_TARGET_RADIO aid={aid} name='{nm}' dy={dy} dx={dx} rect={},{}", r.left, r.top);
                                }
                            }
                        }
                    }
                }
                if let (Some(tr), Ok(edits)) = (target_radio_rect, unsafe { doc.FindAll(TreeScope_Descendants, &conds.1) }) {
                    let r_cy = (tr.top + tr.bottom) / 2;
                    for ei in 0..ecnt {
                        if let Ok(ed) = unsafe { edits.GetElement(ei) } {
                            let er = unsafe { ed.CurrentBoundingRectangle().unwrap_or_default() };
                            let aid = unsafe { ed.CurrentAutomationId().map(|b| b.to_string()).unwrap_or_default() };
                            let e_cy = (er.top + er.bottom) / 2;
                            if (e_cy - r_cy).abs() <= 60 && er.left >= tr.left - 20 {
                                println!("FOUND_INLINE_EDIT aid={aid} rect={},{},{}x{}", er.left, er.top, er.right - er.left, er.bottom - er.top);
                            }
                        }
                    }
                }
                if let Ok(btns) = unsafe { doc.FindAll(TreeScope_Descendants, &conds.2) } {
                    for bi in 0..bcnt {
                        if let Ok(b) = unsafe { btns.GetElement(bi) } {
                            let nm = unsafe { b.CurrentName().map(|x| x.to_string()).unwrap_or_default() };
                            if nm.eq_ignore_ascii_case("save changes") || nm.eq_ignore_ascii_case("simpan perubahan") {
                                let en = unsafe { b.CurrentIsEnabled().map(|v| v.as_bool()).unwrap_or(false) };
                                println!("FOUND_SAVE_BTN name='{nm}' enabled={en}");
                            }
                        }
                    }
                }
            }
        }
        assert!(found_gmail, "No open Chrome Gmail #settings/fwdandpop tab found");
    }
}
