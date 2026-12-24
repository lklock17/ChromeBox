use crate::chrome::{spawn_custom_profile, spawn_standard_profile};
use crate::logger::AppLogger;
#[cfg(windows)]
use crate::otpcepat::{
    format_phone_for_google, is_ambiguous_order_error, otpcepat_create_order, otpcepat_get_status,
    otpcepat_set_status,
};
use crate::scanner::percent_encode_query;
use crate::store::StoreState;
use serde::Serialize;
use std::collections::HashSet;
#[cfg(windows)]
use std::mem::{size_of, ManuallyDrop};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
#[cfg(windows)]
use std::time::{Duration, Instant};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
#[cfg(windows)]
use windows::core::{BOOL, BSTR};
#[cfg(windows)]
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
#[cfg(windows)]
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
#[cfg(windows)]
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
#[cfg(windows)]
use windows::Win32::System::Variant::{
    VariantClear, VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_BSTR, VT_I4,
};
#[cfg(windows)]
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationCondition, IUIAutomationElement,
    IUIAutomationInvokePattern, IUIAutomationLegacyIAccessiblePattern, IUIAutomationTogglePattern,
    IUIAutomationValuePattern, ToggleState_On, TreeScope_Descendants, UIA_AutomationIdPropertyId,
    UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId, UIA_ComboBoxControlTypeId,
    UIA_ControlTypePropertyId, UIA_DocumentControlTypeId, UIA_EditControlTypeId,
    UIA_HyperlinkControlTypeId, UIA_InvokePatternId, UIA_LegacyIAccessiblePatternId,
    UIA_ListItemControlTypeId, UIA_TextControlTypeId, UIA_TogglePatternId, UIA_ValuePatternId,
};
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT, VIRTUAL_KEY, VK_BACK,
    VK_CONTROL, VK_RETURN,
};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetClassNameW, GetForegroundWindow, GetWindowRect,
    GetWindowTextW, GetWindowThreadProcessId, IsWindow, IsWindowVisible, PostMessageW,
    SetCursorPos, SetForegroundWindow, ShowWindow, SW_RESTORE, WM_CLOSE,
};

static LOGIN_JOB_SEQ: AtomicU64 = AtomicU64::new(1);

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoLoginCredentials {
    pub email: String,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub password: String,
    pub totp_secret: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedAccountInput {
    Empty,
    EmailOnly(String),
    AutoLogin(AutoLoginCredentials),
}

fn clean_invisible_chars(s: &str) -> String {
    s.trim()
        .trim_matches(|c| matches!(c, '\u{feff}' | '\u{200b}' | '\u{200c}' | '\u{200d}'))
        .trim()
        .to_string()
}

fn normalize_email(raw: &str) -> String {
    let cleaned = clean_invisible_chars(raw);
    if cleaned.is_empty() {
        return String::new();
    }
    if cleaned.contains('@') {
        return cleaned.split_whitespace().collect::<String>();
    }
    let valid_local = cleaned.len() >= 3
        && cleaned.len() <= 64
        && cleaned
            .chars()
            .next()
            .map(|c| c.is_ascii_alphanumeric())
            .unwrap_or(false)
        && cleaned
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'));
    if valid_local {
        format!("{cleaned}@gmail.com")
    } else {
        String::new()
    }
}

fn normalize_totp_secret(raw: &str) -> String {
    raw.chars()
        .filter(|c| matches!(c.to_ascii_uppercase(), 'A'..='Z' | '2'..='7'))
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

pub fn looks_like_account_input(raw: &str) -> bool {
    let cleaned = clean_invisible_chars(raw);
    if cleaned.is_empty() {
        return false;
    }
    cleaned.contains('|')
        || cleaned.contains("----")
        || (cleaned.contains('@') && !cleaned.chars().any(char::is_whitespace))
}

pub fn parse_profile_account_input(raw: &str) -> ParsedAccountInput {
    let line = clean_invisible_chars(raw);
    if line.is_empty() {
        return ParsedAccountInput::Empty;
    }

    if line.contains('|') {
        let parts: Vec<String> = line.split('|').map(clean_invisible_chars).collect();
        let email = normalize_email(parts.first().map(String::as_str).unwrap_or(""));
        let password = parts.get(1).cloned().unwrap_or_default();
        let mut totp_raw = parts.get(2).cloned().unwrap_or_default();
        if parts.len() >= 4
            && totp_raw.contains('@')
            && !parts[3].contains('@')
            && !parts[3].is_empty()
        {
            totp_raw = parts[3].clone();
        }
        let totp_secret = normalize_totp_secret(&totp_raw);

        if !email.is_empty() && !password.is_empty() {
            return ParsedAccountInput::AutoLogin(AutoLoginCredentials {
                email,
                password,
                totp_secret,
            });
        }
        if password.is_empty() && email.contains('@') {
            return ParsedAccountInput::EmailOnly(email);
        }
        return ParsedAccountInput::Empty;
    }

    if line.contains("----") {
        let parts: Vec<String> = line.split("----").map(clean_invisible_chars).collect();
        let email = normalize_email(parts.first().map(String::as_str).unwrap_or(""));
        let password = parts.get(1).cloned().unwrap_or_default();
        let totp_raw = if parts.len() >= 4 && !parts[3].is_empty() {
            parts[3].as_str()
        } else if parts.len() >= 3 && !parts[2].contains('@') {
            parts[2].as_str()
        } else {
            ""
        };
        let totp_secret = normalize_totp_secret(totp_raw);

        if !email.is_empty() && !password.is_empty() {
            return ParsedAccountInput::AutoLogin(AutoLoginCredentials {
                email,
                password,
                totp_secret,
            });
        }
        if password.is_empty() && email.contains('@') {
            return ParsedAccountInput::EmailOnly(email);
        }
        return ParsedAccountInput::Empty;
    }

    if line.contains('@') && !line.chars().any(char::is_whitespace) {
        return ParsedAccountInput::EmailOnly(line);
    }

    ParsedAccountInput::Empty
}

fn base32_decode(secret: &str) -> Option<Vec<u8>> {
    let cleaned = normalize_totp_secret(secret);
    if cleaned.is_empty() {
        return None;
    }

    let mut out = Vec::with_capacity((cleaned.len() * 5) / 8);
    let mut buffer: u32 = 0;
    let mut bits_left: u8 = 0;

    for ch in cleaned.bytes() {
        let val = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'2'..=b'7' => ch - b'2' + 26,
            _ => return None,
        };
        buffer = (buffer << 5) | (val as u32);
        bits_left += 5;
        if bits_left >= 8 {
            bits_left -= 8;
            out.push(((buffer >> bits_left) & 0xFF) as u8);
        }
    }

    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            let j = i * 4;
            w[i] = u32::from_be_bytes([chunk[j], chunk[j + 1], chunk[j + 2], chunk[j + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut digest = [0u8; 20];
    digest[0..4].copy_from_slice(&h0.to_be_bytes());
    digest[4..8].copy_from_slice(&h1.to_be_bytes());
    digest[8..12].copy_from_slice(&h2.to_be_bytes());
    digest[12..16].copy_from_slice(&h3.to_be_bytes());
    digest[16..20].copy_from_slice(&h4.to_be_bytes());
    digest
}

fn hmac_sha1(key: &[u8], msg: &[u8]) -> [u8; 20] {
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        let hashed = sha1(key);
        k_block[..20].copy_from_slice(&hashed);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }

    let mut i_pad = Vec::with_capacity(64 + msg.len());
    let mut o_pad = Vec::with_capacity(64 + 20);
    for &b in &k_block {
        i_pad.push(b ^ 0x36);
        o_pad.push(b ^ 0x5C);
    }
    i_pad.extend_from_slice(msg);
    let inner_hash = sha1(&i_pad);
    o_pad.extend_from_slice(&inner_hash);
    sha1(&o_pad)
}

pub fn generate_totp_at(secret: &str, unix_secs: u64) -> Option<(String, u64)> {
    let key = base32_decode(secret)?;
    let period = 30u64;
    let counter = unix_secs / period;
    let remaining = period - (unix_secs % period);
    let mac = hmac_sha1(&key, &counter.to_be_bytes());
    let offset = (mac[19] & 0x0F) as usize;
    let bin = ((mac[offset] as u32 & 0x7F) << 24)
        | ((mac[offset + 1] as u32) << 16)
        | ((mac[offset + 2] as u32) << 8)
        | (mac[offset + 3] as u32);
    let code = bin % 1_000_000;
    Some((format!("{code:06}"), remaining))
}

pub fn generate_totp_now(secret: &str) -> Option<(String, u64)> {
    generate_totp_at(secret, now_unix_secs())
}

fn percent_decode_uri_component(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let h1 = (bytes[i + 1] as char).to_digit(16);
            let h2 = (bytes[i + 2] as char).to_digit(16);
            if let (Some(a), Some(b)) = (h1, h2) {
                out.push(((a << 4) | b) as u8);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedTotpInput {
    pub secret: String,
    pub suggested_name: String,
    pub suggested_issuer: String,
}

pub fn parse_totp_input(raw: &str) -> Result<ParsedTotpInput, String> {
    let cleaned = clean_invisible_chars(raw);
    if cleaned.is_empty() {
        return Err(
            "Secret 2FA tidak valid — gunakan Base32 (A-Z, 2-7), URI otpauth://, atau format email|password|2fa"
                .to_string(),
        );
    }

    let mut secret = String::new();
    let mut suggested_name = String::new();
    let mut suggested_issuer = String::new();

    if cleaned.to_lowercase().starts_with("otpauth://") {
        let rest = &cleaned["otpauth://".len()..];
        let rest_lc = rest.to_lowercase();
        let after_kind = if rest_lc.starts_with("totp/") {
            &rest["totp/".len()..]
        } else if rest_lc.starts_with("hotp/") {
            &rest["hotp/".len()..]
        } else {
            rest
        };

        let (raw_label, raw_query) = match after_kind.split_once('?') {
            Some((l, q)) => (l, q),
            None => (after_kind, ""),
        };

        let mut query_issuer = String::new();
        for pair in raw_query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                let k_lc = k.trim().to_lowercase();
                if k_lc == "secret" {
                    secret = normalize_totp_secret(&percent_decode_uri_component(v.trim()));
                } else if k_lc == "issuer" {
                    query_issuer = percent_decode_uri_component(v.trim()).trim().to_string();
                }
            }
        }

        let label = percent_decode_uri_component(raw_label).trim().to_string();
        if let Some((iss, acc)) = label.split_once(':') {
            let iss_t = iss.trim();
            let acc_t = acc.trim();
            suggested_issuer = if !query_issuer.is_empty() {
                query_issuer
            } else {
                iss_t.to_string()
            };
            suggested_name = acc_t.to_string();
        } else {
            suggested_name = label;
            suggested_issuer = query_issuer;
        }
    } else if cleaned.contains('|') || cleaned.contains("----") {
        if let ParsedAccountInput::AutoLogin(creds) = parse_profile_account_input(&cleaned) {
            if !creds.totp_secret.is_empty() {
                secret = creds.totp_secret;
                suggested_name = creds.email;
            }
        }
    } else {
        secret = normalize_totp_secret(&cleaned);
    }

    if secret.len() < 8 || generate_totp_now(&secret).is_none() {
        return Err(
            "Secret 2FA tidak valid — gunakan Base32 (A-Z, 2-7), URI otpauth://, atau format email|password|2fa"
                .to_string(),
        );
    }

    Ok(ParsedTotpInput {
        secret,
        suggested_name,
        suggested_issuer,
    })
}

#[derive(Debug, Clone)]
pub struct AutoLoginOptions {
    pub auto_skip_manual: bool,
    pub close_window_on_finish: bool,
    pub timeout_secs: u64,
    /// Selesaikan reCAPTCHA otomatis (centang + audio challenge via Deepgram).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub auto_solve_captcha: bool,
}

impl Default for AutoLoginOptions {
    fn default() -> Self {
        Self {
            auto_skip_manual: false,
            close_window_on_finish: false,
            timeout_secs: 180,
            auto_solve_captcha: true,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoLoginJobSnapshot {
    pub job_id: String,
    pub directory: String,
    pub email: String,
    pub has_totp: bool,
    /// "launching" | "running" | "waiting_manual" | "needs_manual" | "success" | "failed" | "cancelled"
    pub status: String,
    pub step: String,
    pub started_at: u64,
    pub updated_at: u64,
}

pub struct AutoLoginState {
    app: AppHandle,
    #[cfg_attr(not(windows), allow(dead_code))]
    store: Arc<StoreState>,
    logger: Arc<AppLogger>,
    jobs: Mutex<Vec<AutoLoginJobSnapshot>>,
    cancelled: Mutex<HashSet<String>>,
    #[cfg_attr(not(windows), allow(dead_code))]
    launch_gate: Mutex<()>,
}

impl AutoLoginState {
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

    pub fn snapshot(&self) -> Vec<AutoLoginJobSnapshot> {
        self.jobs
            .lock()
            .map(|j| j.clone())
            .unwrap_or_default()
    }

    pub fn get_job(&self, job_id: &str) -> Option<AutoLoginJobSnapshot> {
        self.jobs
            .lock()
            .ok()
            .and_then(|j| j.iter().find(|x| x.job_id == job_id).cloned())
    }

    fn emit_snapshot(&self) {
        let snap = self.snapshot();
        let _ = self.app.emit("auto-login-updated", snap);
    }

    fn update_job(&self, job_id: &str, status: &str, step: impl Into<String>) {
        let step_str = step.into();
        let now = now_unix_secs();
        let mut prev_step = String::new();
        let mut prev_status = String::new();
        if let Ok(mut jobs) = self.jobs.lock() {
            if let Some(job) = jobs.iter_mut().find(|j| j.job_id == job_id) {
                prev_step = job.step.clone();
                prev_status = job.status.clone();
                job.status = status.to_string();
                job.step = step_str.clone();
                job.updated_at = now;
            }
        }
        if prev_step != step_str || prev_status != status {
            let lvl = match status {
                "success" => "success",
                "failed" => "error",
                "waiting_manual" | "needs_manual" | "cancelled" => "warn",
                _ => "info",
            };
            self.logger.log(lvl, "login", format!("[{job_id}] {step_str}"));
        }
        self.emit_snapshot();
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    fn is_cancelled(&self, job_id: &str) -> bool {
        self.cancelled
            .lock()
            .map(|c| c.contains(job_id))
            .unwrap_or(false)
    }

    pub fn cancel_job(&self, job_id: &str) -> Vec<AutoLoginJobSnapshot> {
        if let Ok(mut c) = self.cancelled.lock() {
            c.insert(job_id.to_string());
        }
        if let Ok(mut jobs) = self.jobs.lock() {
            if let Some(job) = jobs.iter_mut().find(|j| j.job_id == job_id) {
                if matches!(job.status.as_str(), "launching" | "running" | "waiting_manual") {
                    job.status = "cancelled".to_string();
                    job.step = "Auto-login dihentikan oleh pengguna".to_string();
                    job.updated_at = now_unix_secs();
                }
            }
        }
        let snap = self.snapshot();
        let _ = self.app.emit("auto-login-updated", snap.clone());
        snap
    }

    pub fn dismiss_job(&self, job_id: &str) -> Vec<AutoLoginJobSnapshot> {
        if let Ok(mut jobs) = self.jobs.lock() {
            jobs.retain(|j| j.job_id != job_id);
        }
        if let Ok(mut c) = self.cancelled.lock() {
            c.remove(job_id);
        }
        let snap = self.snapshot();
        let _ = self.app.emit("auto-login-updated", snap.clone());
        snap
    }

    pub fn start_job(
        self: &Arc<Self>,
        chrome_exe: PathBuf,
        user_data_override: String,
        directory: String,
        creds: AutoLoginCredentials,
        is_custom_dir: bool,
        extra_launch_args: String,
    ) -> Result<AutoLoginJobSnapshot, String> {
        self.start_job_with_options(
            chrome_exe,
            user_data_override,
            directory,
            creds,
            is_custom_dir,
            extra_launch_args,
            AutoLoginOptions::default(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_job_with_options(
        self: &Arc<Self>,
        chrome_exe: PathBuf,
        user_data_override: String,
        directory: String,
        creds: AutoLoginCredentials,
        is_custom_dir: bool,
        extra_launch_args: String,
        options: AutoLoginOptions,
    ) -> Result<AutoLoginJobSnapshot, String> {
        let seq = LOGIN_JOB_SEQ.fetch_add(1, Ordering::Relaxed);
        let job_id = format!("login-{seq}");
        let now = now_unix_secs();

        let job = AutoLoginJobSnapshot {
            job_id: job_id.clone(),
            directory: directory.clone(),
            email: creds.email.clone(),
            has_totp: !creds.totp_secret.is_empty(),
            status: "launching".to_string(),
            step: format!("Membuka Chrome untuk {}...", creds.email),
            started_at: now,
            updated_at: now,
        };

        if let Ok(mut jobs) = self.jobs.lock() {
            if jobs.len() >= 10 {
                if let Some(idx) = jobs.iter().position(|j| {
                    matches!(
                        j.status.as_str(),
                        "success" | "needs_manual" | "failed" | "cancelled"
                    )
                }) {
                    jobs.remove(idx);
                }
            }
            jobs.push(job.clone());
        }
        self.emit_snapshot();

        let mgr = Arc::clone(self);
        thread::spawn(move || {
            run_auto_login_worker(
                mgr,
                job_id,
                chrome_exe,
                user_data_override,
                directory,
                creds,
                is_custom_dir,
                extra_launch_args,
                options,
            );
        });

        Ok(job)
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoogleChallengeKind {
    QrVerify,
    PhoneEntry,
    SmsCode,
    Totp,
    Other,
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn classify_google_challenge(cur_url_lc: &str, page_text_lc: &str) -> GoogleChallengeKind {
    let is_qr_verify = page_text_lc.contains("scan the qr code")
        || page_text_lc.contains("pindai kode qr")
        || page_text_lc.contains("scan qr code")
        || page_text_lc.contains("verify your info to continue")
        || page_text_lc.contains("verifikasi info anda untuk melanjutkan")
        || page_text_lc.contains("g.co/verify/")
        || ((page_text_lc.contains("qr code") || page_text_lc.contains("kode qr"))
            && (page_text_lc.contains("scan")
                || page_text_lc.contains("pindai")
                || page_text_lc.contains("camera")
                || page_text_lc.contains("kamera")));
    if is_qr_verify {
        return GoogleChallengeKind::QrVerify;
    }

    let is_totp_marker = cur_url_lc.contains("/challenge/totp")
        || page_text_lc.contains("google authenticator")
        || page_text_lc.contains("authenticator app")
        || page_text_lc.contains("aplikasi authenticator")
        || page_text_lc.contains("aplikasi autentikator");

    let has_sent_code_phrase = page_text_lc.contains("text message with a 6-digit")
        || page_text_lc.contains("pesan teks berisi kode 6 digit")
        || page_text_lc.contains("pesan teks berisi kode verifikasi 6 digit")
        || page_text_lc.contains("was just sent to")
        || page_text_lc.contains("was sent to")
        || page_text_lc.contains("code was sent")
        || page_text_lc.contains("code sent to")
        || page_text_lc.contains("baru saja dikirim ke")
        || page_text_lc.contains("telah dikirim ke")
        || page_text_lc.contains("sudah dikirim ke")
        || page_text_lc.contains("kode dikirim ke")
        || page_text_lc.contains("kode verifikasi dikirim")
        || page_text_lc.contains("sent a text")
        || page_text_lc.contains("sent a verification code")
        || page_text_lc.contains("mengirim pesan teks")
        || page_text_lc.contains("mengirim sms")
        || page_text_lc.contains("mengirimkan kode");

    let is_sms_challenge_url = cur_url_lc.contains("/challenge/ipp")
        || cur_url_lc.contains("/challenge/sms")
        || cur_url_lc.contains("/challenge/iap")
        || cur_url_lc.contains("/idv");
    let is_sms_code = has_sent_code_phrase
        || (!is_totp_marker
            && (page_text_lc.contains("enter the code")
                || page_text_lc.contains("masukkan kode")
                || (is_sms_challenge_url
                    && (page_text_lc.contains("g-")
                        || page_text_lc.contains("enter code")
                        || page_text_lc.contains("didn't get it")
                        || page_text_lc.contains("tidak menerima kode")
                        || page_text_lc.contains("resend")))));

    let has_explicit_phone_prompt = page_text_lc.contains("enter a phone number")
        || page_text_lc.contains("masukkan nomor telepon")
        || page_text_lc.contains("phone number to get a text")
        || page_text_lc.contains("nomor telepon untuk mendapatkan pesan teks")
        || page_text_lc.contains("get a text message with a verification code")
        || page_text_lc.contains("mendapatkan pesan teks dengan kode verifikasi");
    let is_phone_entry = !cur_url_lc.contains("/identifier")
        && !has_sent_code_phrase
        && (has_explicit_phone_prompt
            || (!is_sms_code
                && (cur_url_lc.contains("/challenge/iap")
                    || cur_url_lc.contains("/challenge/ipp")
                    || cur_url_lc.contains("/idv"))
                && (page_text_lc.contains("phone number")
                    || page_text_lc.contains("nomor telepon"))));
    if is_phone_entry {
        return GoogleChallengeKind::PhoneEntry;
    }

    if is_sms_code {
        return GoogleChallengeKind::SmsCode;
    }

    if is_totp_marker {
        return GoogleChallengeKind::Totp;
    }

    GoogleChallengeKind::Other
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn resolve_google_challenge_kind(
    cur_url_lc: &str,
    page_text_lc: &str,
    phone_id_present: bool,
    sms_pin_id_present: bool,
) -> GoogleChallengeKind {
    if sms_pin_id_present {
        return GoogleChallengeKind::SmsCode;
    }
    let raw = classify_google_challenge(cur_url_lc, page_text_lc);
    if phone_id_present
        && raw != GoogleChallengeKind::QrVerify
        && raw != GoogleChallengeKind::SmsCode
    {
        GoogleChallengeKind::PhoneEntry
    } else {
        raw
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn is_hard_manual_rejection(cur_url_lc: &str, page_text_lc: &str) -> bool {
    cur_url_lc.contains("/signin/rejected")
        || [
            "couldn't sign you in",
            "google couldn't verify this account",
            "tidak dapat memverifikasi bahwa akun ini milik",
            "too many failed attempts",
            "terlalu banyak percobaan yang gagal",
        ]
        .iter()
        .any(|p| page_text_lc.contains(p))
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn should_poll_active_otp(
    sms_code_submitted: bool,
    challenge_kind: GoogleChallengeKind,
    sms_pin_id_present: bool,
    cur_url_lc: &str,
    page_text_lc: &str,
) -> bool {
    if sms_code_submitted
        || matches!(
            challenge_kind,
            GoogleChallengeKind::PhoneEntry
                | GoogleChallengeKind::QrVerify
                | GoogleChallengeKind::Totp
        )
        || is_hard_manual_rejection(cur_url_lc, page_text_lc)
    {
        return false;
    }
    if sms_pin_id_present || challenge_kind == GoogleChallengeKind::SmsCode {
        return true;
    }
    cur_url_lc.contains("/challenge/")
        || cur_url_lc.contains("/speedbump/")
        || cur_url_lc.contains("/idv")
        || page_text_lc.contains("verify your identity")
        || page_text_lc.contains("verifikasi identitas")
        || page_text_lc.contains("verify it's you")
        || page_text_lc.contains("verifikasi diri anda")
        || page_text_lc.contains("something unusual about your activity")
        || page_text_lc.contains("aktivitas yang tidak biasa")
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn should_enter_manual_phone_handoff(
    otp_ready: bool,
    challenge_kind: GoogleChallengeKind,
    phone_id_present: bool,
    sms_pin_id_present: bool,
    has_totp_secret: bool,
    totp_fill_count: u32,
) -> bool {
    if otp_ready {
        return false;
    }
    if phone_id_present || challenge_kind == GoogleChallengeKind::PhoneEntry {
        return true;
    }
    if sms_pin_id_present || challenge_kind == GoogleChallengeKind::SmsCode {
        return !has_totp_secret || totp_fill_count > 0;
    }
    false
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn is_otpcepat_order_terminated(status: &str) -> bool {
    let st = status.trim().to_lowercase();
    ["cancel", "batal", "expir", "refund", "failed", "gagal"]
        .iter()
        .any(|k| st.contains(k))
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn values_match_after_fill(expected: &str, readback: &str) -> bool {
    if readback.trim() == expected.trim() {
        return true;
    }
    let exp_digits: String = expected.chars().filter(|c| c.is_ascii_digit()).collect();
    let rb_digits: String = readback.chars().filter(|c| c.is_ascii_digit()).collect();
    if exp_digits.len() >= 6 && rb_digits.len() >= 6 {
        if exp_digits == rb_digits {
            return true;
        }
        fn norm(s: &str) -> &str {
            s.strip_prefix("62")
                .or_else(|| s.strip_prefix('0'))
                .unwrap_or(s)
        }
        let exp_n = norm(&exp_digits);
        let rb_n = norm(&rb_digits);
        if exp_n.len() >= 6 && rb_n.len() >= 6 && exp_n == rb_n {
            return true;
        }
    }
    false
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn should_click_try_another_way(
    has_totp_secret: bool,
    clicked_try_another: u32,
    cur_url_lc: &str,
    page_text_lc: &str,
    challenge_kind: GoogleChallengeKind,
    otp_ready: bool,
    has_active_otp_order: bool,
) -> bool {
    if !has_totp_secret || clicked_try_another >= 2 || has_active_otp_order {
        return false;
    }
    if !cur_url_lc.contains("/challenge/")
        || cur_url_lc.contains("/challenge/selection")
        || cur_url_lc.contains("/challenge/totp")
        || cur_url_lc.contains("/challenge/pwd")
    {
        return false;
    }
    if page_text_lc.trim().is_empty() {
        return false;
    }
    if challenge_kind == GoogleChallengeKind::PhoneEntry
        || challenge_kind == GoogleChallengeKind::QrVerify
    {
        return false;
    }
    if otp_ready
        && (cur_url_lc.contains("/challenge/iap")
            || cur_url_lc.contains("/challenge/ipp")
            || cur_url_lc.contains("/challenge/idv")
            || cur_url_lc.contains("/challenge/sms")
            || page_text_lc.contains("something unusual about your activity")
            || page_text_lc.contains("aktivitas yang tidak biasa"))
    {
        return false;
    }
    true
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn should_skip_speedbump(
    cur_url_lc: &str,
    page_text_lc: &str,
    phone_id_present: bool,
) -> bool {
    if phone_id_present
        || cur_url_lc.contains("/speedbump/idv")
        || page_text_lc.contains("enter a phone number")
        || page_text_lc.contains("masukkan nomor telepon")
        || page_text_lc.contains("scan the qr code")
        || page_text_lc.contains("pindai kode qr")
        || page_text_lc.contains("verification code")
        || page_text_lc.contains("kode verifikasi")
    {
        return false;
    }
    cur_url_lc.contains("gds.google.com")
        || cur_url_lc.contains("/speedbump/")
        || page_text_lc.contains("set a home address")
        || page_text_lc.contains("tetapkan alamat rumah")
}

#[cfg(windows)]
mod win_auto_login {
    use super::*;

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

    fn from_str(val: &str) -> Self {
        Self(VARIANT {
            Anonymous: VARIANT_0 {
                Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                    vt: VT_BSTR,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: VARIANT_0_0_0 {
                        bstrVal: ManuallyDrop::new(BSTR::from(val)),
                    },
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

struct LoginUiaConditions {
    doc: IUIAutomationCondition,
    edit: IUIAutomationCondition,
    combo_box: IUIAutomationCondition,
    button: IUIAutomationCondition,
    link: IUIAutomationCondition,
    list_item: IUIAutomationCondition,
    text: IUIAutomationCondition,
    phone_number_id: IUIAutomationCondition,
    sms_pin_id: IUIAutomationCondition,
    captcha_anchor: IUIAutomationCondition,
    checkbox: IUIAutomationCondition,
}

impl LoginUiaConditions {
    unsafe fn new(uia: &IUIAutomation) -> Result<Self, String> {
        let v_doc = OwnedVariant::from_i32(UIA_DocumentControlTypeId.0);
        let v_edit = OwnedVariant::from_i32(UIA_EditControlTypeId.0);
        let v_combo = OwnedVariant::from_i32(UIA_ComboBoxControlTypeId.0);
        let v_btn = OwnedVariant::from_i32(UIA_ButtonControlTypeId.0);
        let v_link = OwnedVariant::from_i32(UIA_HyperlinkControlTypeId.0);
        let v_li = OwnedVariant::from_i32(UIA_ListItemControlTypeId.0);
        let v_text = OwnedVariant::from_i32(UIA_TextControlTypeId.0);
        let v_phone_id = OwnedVariant::from_str("phoneNumberId");
        let v_sms_pin_id = OwnedVariant::from_str("idvPin");
        let v_captcha_anchor = OwnedVariant::from_str("recaptcha-anchor");
        let v_checkbox = OwnedVariant::from_i32(UIA_CheckBoxControlTypeId.0);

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
            link: uia
                .CreatePropertyCondition(UIA_ControlTypePropertyId, v_link.as_ref())
                .map_err(|e| e.to_string())?,
            list_item: uia
                .CreatePropertyCondition(UIA_ControlTypePropertyId, v_li.as_ref())
                .map_err(|e| e.to_string())?,
            text: uia
                .CreatePropertyCondition(UIA_ControlTypePropertyId, v_text.as_ref())
                .map_err(|e| e.to_string())?,
            phone_number_id: uia
                .CreatePropertyCondition(UIA_AutomationIdPropertyId, v_phone_id.as_ref())
                .map_err(|e| e.to_string())?,
            sms_pin_id: uia
                .CreatePropertyCondition(UIA_AutomationIdPropertyId, v_sms_pin_id.as_ref())
                .map_err(|e| e.to_string())?,
            captcha_anchor: uia
                .CreatePropertyCondition(UIA_AutomationIdPropertyId, v_captcha_anchor.as_ref())
                .map_err(|e| e.to_string())?,
            checkbox: uia
                .CreatePropertyCondition(UIA_ControlTypePropertyId, v_checkbox.as_ref())
                .map_err(|e| e.to_string())?,
        })
    }
}

fn normalize_page_text(s: &str) -> String {
    s.replace(['’', '‘'], "'")
        .replace(['“', '”'], "\"")
        .to_lowercase()
}

fn is_address_bar_name(name_lc: &str) -> bool {
    name_lc.contains("address and search")
        || name_lc.contains("bilah alamat")
        || name_lc.contains("omnibox")
        || name_lc.contains("address bar")
}

unsafe extern "system" fn enum_chrome_hwnd_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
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
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w < 150 || h < 150 {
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

fn enum_visible_chrome_hwnds() -> Vec<(isize, String)> {
    let mut out: Vec<(isize, String)> = Vec::new();
    let ptr = &mut out as *mut Vec<(isize, String)> as isize;
    unsafe {
        let _ = EnumWindows(Some(enum_chrome_hwnd_cb), LPARAM(ptr));
    }
    out
}

unsafe fn find_best_document(
    win: &IUIAutomationElement,
    conds: &LoginUiaConditions,
) -> Option<(IUIAutomationElement, String)> {
    let Ok(docs) = win.FindAll(TreeScope_Descendants, &conds.doc) else {
        return None;
    };
    let Ok(count) = docs.Length() else {
        return None;
    };

    let mut best: Option<(i32, IUIAutomationElement, String)> = None;
    for i in 0..count.min(16) {
        let Ok(d) = docs.GetElement(i) else {
            continue;
        };
        let doc_url = d
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .ok()
            .and_then(|vp| vp.CurrentValue().ok())
            .map(|b| b.to_string())
            .unwrap_or_default();
        let url_lc = doc_url.trim().to_lowercase();
        let name_lc = d
            .CurrentName()
            .map(|b| normalize_page_text(&b.to_string()))
            .unwrap_or_default();

        let mut score = 0i32;
        if url_lc.contains("cb_login=")
            || url_lc.contains("accounts.google.com")
            || url_lc.contains("mail.google.com")
            || url_lc.contains("gds.google.com")
        {
            score += 100;
        }
        if url_lc.starts_with("https://") || url_lc.starts_with("http://") {
            score += 50;
        }
        if name_lc.contains("sign in")
            || name_lc.contains("gmail")
            || name_lc.contains("google")
            || name_lc.contains("masuk")
            || name_lc.contains("2-step")
            || name_lc.contains("verifikasi")
        {
            score += 30;
        }
        if let Ok(rect) = d.CurrentBoundingRectangle() {
            if (rect.right - rect.left) >= 300 && (rect.bottom - rect.top) >= 200 {
                score += 20;
            }
        }
        if url_lc.starts_with("chrome://")
            || url_lc.starts_with("chrome-untrusted://")
            || url_lc.starts_with("about:")
        {
            score -= 80;
        }

        if best.as_ref().map(|(s, _, _)| score > *s).unwrap_or(true) {
            best = Some((score, d, doc_url));
        }
    }

    best.map(|(_, d, url)| (d, url))
}

unsafe fn read_window_url(
    win: &IUIAutomationElement,
    doc_url: &str,
    conds: &LoginUiaConditions,
) -> String {
    let doc_lc = doc_url.trim().to_lowercase();
    if doc_lc.starts_with("http://")
        || doc_lc.starts_with("https://")
        || doc_lc.contains(".google.com")
    {
        return doc_url.trim().to_string();
    }

    let Ok(edits) = win.FindAll(TreeScope_Descendants, &conds.edit) else {
        return doc_url.trim().to_string();
    };
    let Ok(count) = edits.Length() else {
        return doc_url.trim().to_string();
    };
    let mut fallback_url = String::new();
    for i in 0..count.min(40) {
        let Ok(ed) = edits.GetElement(i) else {
            continue;
        };
        let Ok(vp) = ed.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
        else {
            continue;
        };
        let Ok(val) = vp.CurrentValue() else {
            continue;
        };
        let s = val.to_string().trim().to_string();
        if s.is_empty() {
            continue;
        }
        let s_lc = s.to_lowercase();
        let name_lc = ed
            .CurrentName()
            .map(|b| normalize_page_text(&b.to_string()))
            .unwrap_or_default();

        if s_lc.contains("accounts.google.com")
            || s_lc.contains("mail.google.com")
            || s_lc.contains("gds.google.com")
        {
            return s;
        }
        if is_address_bar_name(&name_lc)
            || s_lc.contains("google.com")
            || s_lc.starts_with("http://")
            || s_lc.starts_with("https://")
            || s_lc.starts_with("chrome://")
        {
            if fallback_url.is_empty() || is_address_bar_name(&name_lc) {
                fallback_url = s;
            }
        }
    }
    if !fallback_url.is_empty() {
        fallback_url
    } else {
        doc_url.trim().to_string()
    }
}

unsafe fn read_doc_text(doc: &IUIAutomationElement, conds: &LoginUiaConditions) -> String {
    let mut parts = Vec::new();
    for cond in [
        &conds.text,
        &conds.button,
        &conds.link,
        &conds.list_item,
        &conds.edit,
    ] {
        if let Ok(els) = doc.FindAll(TreeScope_Descendants, cond) {
            if let Ok(cnt) = els.Length() {
                for i in 0..cnt.min(300) {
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
    normalize_page_text(&parts.join("\n"))
}

unsafe fn invoke_uia_element(el: &IUIAutomationElement) -> bool {
    if let Ok(ip) = el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
        if ip.Invoke().is_ok() {
            return true;
        }
    }
    if let Ok(lp) =
        el.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId)
    {
        if lp.DoDefaultAction().is_ok() {
            return true;
        }
    }
    false
}

unsafe fn click_exact_element(
    root: &IUIAutomationElement,
    conds: &LoginUiaConditions,
    names_lc: &[&str],
) -> bool {
    for cond in [&conds.button, &conds.link] {
        let Ok(els) = root.FindAll(TreeScope_Descendants, cond) else {
            continue;
        };
        let Ok(cnt) = els.Length() else {
            continue;
        };
        for i in 0..cnt.min(60) {
            let Ok(el) = els.GetElement(i) else {
                continue;
            };
            let enabled = el.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(false);
            if !enabled {
                continue;
            }
            let Ok(name) = el.CurrentName() else {
                continue;
            };
            let nm = normalize_page_text(name.to_string().trim());
            if names_lc.iter().any(|&target| nm == target) && invoke_uia_element(&el) {
                return true;
            }
        }
    }
    false
}

unsafe fn click_contains_element(
    root: &IUIAutomationElement,
    conds: &LoginUiaConditions,
    needles_lc: &[&str],
) -> bool {
    for cond in [&conds.link, &conds.list_item, &conds.button, &conds.text] {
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
            let Ok(name) = el.CurrentName() else {
                continue;
            };
            let nm = normalize_page_text(name.to_string().trim());
            if needles_lc.iter().any(|&n| nm.contains(n)) && invoke_uia_element(&el) {
                return true;
            }
        }
    }
    false
}

/// Cari checkbox reCAPTCHA ("I'm not a robot") lewat UI Automation lalu klik.
/// Return `true` bila checkbox ditemukan, terlihat, dan berhasil diklik.
unsafe fn uia_try_click_recaptcha(
    root: &IUIAutomationElement,
    conds: &LoginUiaConditions,
    hwnd: isize,
    log: &mut dyn FnMut(&str),
) -> bool {
    let mut target: Option<IUIAutomationElement> = None;

    if let Ok(el) = root.FindFirst(TreeScope_Descendants, &conds.captcha_anchor) {
        target = Some(el);
    }
    if target.is_none() {
        if let Ok(els) = root.FindAll(TreeScope_Descendants, &conds.checkbox) {
            if let Ok(cnt) = els.Length() {
                for i in 0..cnt.min(80) {
                    if let Ok(el) = els.GetElement(i) {
                        let name = el
                            .CurrentName()
                            .map(|b| normalize_page_text(&b.to_string()))
                            .unwrap_or_default();
                        if ["not a robot", "bukan robot"]
                            .iter()
                            .any(|k| name.contains(k))
                        {
                            target = Some(el);
                            break;
                        }
                    }
                }
            }
        }
    }

    let Some(el) = target else {
        return false;
    };
    if !el.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(false) {
        return false;
    }
    if el.CurrentIsOffscreen().map(|b| b.as_bool()).unwrap_or(false) {
        return false;
    }
    log("[*] [Captcha] Checkbox 'I'm not a robot' ditemukan via UIA — mengklik...");
    force_foreground_window(HWND(hwnd as *mut core::ffi::c_void));
    thread::sleep(Duration::from_millis(120));
    click_element_center(&el);
    true
}

/// Apakah checkbox reCAPTCHA sudah tercentang (toggle On)?
unsafe fn is_recaptcha_checked(
    root: &IUIAutomationElement,
    conds: &LoginUiaConditions,
) -> bool {
    if let Ok(el) = root.FindFirst(TreeScope_Descendants, &conds.captcha_anchor) {
        if let Ok(tp) = el.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
            if let Ok(state) = tp.CurrentToggleState() {
                return state == ToggleState_On;
            }
        }
    }
    false
}

unsafe fn find_edit_in_container(
    container: &IUIAutomationElement,
    cond: &IUIAutomationCondition,
    want_password: bool,
    preferred_keywords: &[&str],
    require_keyword_match: bool,
) -> Option<IUIAutomationElement> {
    let els = container.FindAll(TreeScope_Descendants, cond).ok()?;
    let cnt = els.Length().ok()?;
    let phone_only = preferred_keywords.contains(&"phone") && !preferred_keywords.contains(&"email");
    let mut offscreen_kw: Option<IUIAutomationElement> = None;
    let mut fallback: Option<IUIAutomationElement> = None;
    let mut offscreen_fallback: Option<IUIAutomationElement> = None;

    for i in 0..cnt.min(40) {
        let Ok(ed) = els.GetElement(i) else {
            continue;
        };
        let enabled = ed.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(false);
        if !enabled {
            continue;
        }
        let Ok(rect) = ed.CurrentBoundingRectangle() else {
            continue;
        };
        if (rect.right - rect.left) < 12 || (rect.bottom - rect.top) < 8 {
            continue;
        }
        let is_offscreen = ed
            .CurrentIsOffscreen()
            .map(|b| b.as_bool())
            .unwrap_or(false);
        let is_pw = ed
            .CurrentIsPassword()
            .map(|b| b.as_bool())
            .unwrap_or(false);
        let name = ed
            .CurrentName()
            .map(|b| normalize_page_text(&b.to_string()))
            .unwrap_or_default();

        if is_address_bar_name(&name) {
            continue;
        }

        if want_password {
            if is_pw || name.contains("password") || name.contains("sandi") {
                if !is_offscreen {
                    return Some(ed);
                }
                if offscreen_kw.is_none() {
                    offscreen_kw = Some(ed);
                }
            }
            continue;
        }

        if is_pw {
            continue;
        }
        if phone_only && (name.contains("email") || name.contains("surel")) {
            continue;
        }
        if preferred_keywords.iter().any(|&kw| name.contains(kw)) {
            if !is_offscreen {
                return Some(ed);
            }
            if offscreen_kw.is_none() {
                offscreen_kw = Some(ed);
            }
            continue;
        }
        if !require_keyword_match {
            if !is_offscreen {
                if fallback.is_none() {
                    fallback = Some(ed);
                }
            } else if offscreen_fallback.is_none() {
                offscreen_fallback = Some(ed);
            }
        }
    }

    if offscreen_kw.is_some() {
        offscreen_kw
    } else if require_keyword_match {
        None
    } else {
        fallback.or(offscreen_fallback)
    }
}

unsafe fn find_visible_element_by_cond(
    doc_opt: &Option<IUIAutomationElement>,
    win: &IUIAutomationElement,
    cond: &IUIAutomationCondition,
) -> Option<IUIAutomationElement> {
    let check_root = |root: &IUIAutomationElement| -> Option<IUIAutomationElement> {
        let el = root.FindFirst(TreeScope_Descendants, cond).ok()?;
        let enabled = el.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(false);
        if !enabled {
            return None;
        }
        let rect = el.CurrentBoundingRectangle().ok()?;
        if (rect.right - rect.left) < 12 || (rect.bottom - rect.top) < 8 {
            return None;
        }
        Some(el)
    };
    if let Some(doc) = doc_opt {
        if let Some(found) = check_root(doc) {
            return Some(found);
        }
    }
    check_root(win)
}

unsafe fn find_phone_edit(
    doc_opt: &Option<IUIAutomationElement>,
    win: &IUIAutomationElement,
    conds: &LoginUiaConditions,
) -> Option<IUIAutomationElement> {
    if let Some(exact) = find_visible_element_by_cond(doc_opt, win, &conds.phone_number_id) {
        return Some(exact);
    }
    let kws = &["phone", "telepon", "ponsel", "nomor", "number"];
    if let Some(doc) = doc_opt {
        if let Some(found) = find_edit_in_container(doc, &conds.edit, false, kws, false) {
            return Some(found);
        }
    }
    find_edit_in_container(win, &conds.edit, false, kws, true)
}

unsafe fn find_sms_code_edit(
    doc_opt: &Option<IUIAutomationElement>,
    win: &IUIAutomationElement,
    conds: &LoginUiaConditions,
) -> Option<IUIAutomationElement> {
    if let Some(exact) = find_visible_element_by_cond(doc_opt, win, &conds.sms_pin_id) {
        return Some(exact);
    }
    let kws = &["code", "kode", "enter", "verification", "verifikasi"];
    match doc_opt {
        Some(doc) => find_doc_edit(doc, conds, false, kws),
        None => find_win_auth_edit(win, conds, false, kws),
    }
}

unsafe fn find_doc_edit(
    doc: &IUIAutomationElement,
    conds: &LoginUiaConditions,
    want_password: bool,
    preferred_keywords: &[&str],
) -> Option<IUIAutomationElement> {
    if let Some(found) = find_edit_in_container(doc, &conds.edit, want_password, preferred_keywords, false) {
        return Some(found);
    }
    if !want_password {
        return find_edit_in_container(doc, &conds.combo_box, false, preferred_keywords, false);
    }
    None
}

unsafe fn find_win_auth_edit(
    win: &IUIAutomationElement,
    conds: &LoginUiaConditions,
    want_password: bool,
    preferred_keywords: &[&str],
) -> Option<IUIAutomationElement> {
    if let Some(found) = find_edit_in_container(win, &conds.edit, want_password, preferred_keywords, true) {
        return Some(found);
    }
    if !want_password {
        return find_edit_in_container(win, &conds.combo_box, false, preferred_keywords, true);
    }
    None
}

fn send_key_chord(vk1: VIRTUAL_KEY, vk2: VIRTUAL_KEY) {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk1,
                    wScan: 0,
                    dwFlags: Default::default(),
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk2,
                    wScan: 0,
                    dwFlags: Default::default(),
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk2,
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk1,
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
    ];
    unsafe {
        let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

fn send_single_vk(vk: VIRTUAL_KEY) {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: Default::default(),
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
    ];
    unsafe {
        let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

fn send_unicode_string(text: &str) {
    for unit in text.encode_utf16() {
        let inputs = [
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0),
                        wScan: unit,
                        dwFlags: KEYEVENTF_UNICODE,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0),
                        wScan: unit,
                        dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
        ];
        unsafe {
            let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
        }
        thread::sleep(Duration::from_millis(15));
    }
}

unsafe fn click_element_center(el: &IUIAutomationElement) {
    let Ok(rect) = el.CurrentBoundingRectangle() else {
        return;
    };
    let w = rect.right - rect.left;
    let h = rect.bottom - rect.top;
    if w <= 0 || h <= 0 {
        return;
    }
    let cx = rect.left + w / 2;
    let cy = rect.top + h / 2;
    let _ = SetCursorPos(cx, cy);
    thread::sleep(Duration::from_millis(30));
    let inputs = [
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: 0,
                    dwFlags: MOUSEEVENTF_LEFTDOWN,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: 0,
                    dwFlags: MOUSEEVENTF_LEFTUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
    ];
    let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
    thread::sleep(Duration::from_millis(60));
}

unsafe fn force_foreground_window(hwnd_win: HWND) {
    let _ = ShowWindow(hwnd_win, SW_RESTORE);
    let fg = GetForegroundWindow();
    let fg_tid = if !fg.0.is_null() {
        GetWindowThreadProcessId(fg, None)
    } else {
        0
    };
    let cur_tid = GetCurrentThreadId();
    if fg_tid != 0 && fg_tid != cur_tid {
        let attached = AttachThreadInput(cur_tid, fg_tid, true).as_bool();
        let _ = BringWindowToTop(hwnd_win);
        let _ = SetForegroundWindow(hwnd_win);
        if attached {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
    } else {
        let _ = BringWindowToTop(hwnd_win);
        let _ = SetForegroundWindow(hwnd_win);
    }
}

unsafe fn read_uia_input_value(el: &IUIAutomationElement) -> String {
    if let Ok(vp) = el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) {
        if let Ok(v) = vp.CurrentValue() {
            return v.to_string();
        }
    }
    if let Ok(lp) =
        el.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId)
    {
        if let Ok(v) = lp.CurrentValue() {
            return v.to_string();
        }
    }
    String::new()
}

unsafe fn fill_uia_input(
    hwnd: isize,
    el: &IUIAutomationElement,
    value: &str,
    is_password: bool,
    force_keyboard: bool,
) -> bool {
    let vp_opt = el
        .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
        .ok();
    let lp_opt = el
        .GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId)
        .ok();

    if !force_keyboard {
        // Layer 1: Focus + UIA ValuePattern::SetValue
        if let Some(ref vp) = vp_opt {
            let _ = el.SetFocus();
            thread::sleep(Duration::from_millis(80));
            if vp.SetValue(&BSTR::from(value)).is_ok() {
                thread::sleep(Duration::from_millis(150));
                if is_password {
                    return true;
                }
                if values_match_after_fill(value, &read_uia_input_value(el)) {
                    return true;
                }
            }
        }
        // Layer 2: UIA LegacyIAccessiblePattern::SetValue
        if let Some(ref lp) = lp_opt {
            if lp.SetValue(&BSTR::from(value)).is_ok() {
                thread::sleep(Duration::from_millis(150));
                if is_password {
                    return true;
                }
                if values_match_after_fill(value, &read_uia_input_value(el)) {
                    return true;
                }
            }
        }
    }

    // Layer 3: AttachThreadInput foreground + click center + Ctrl+A / Backspace / Unicode SendInput
    let hwnd_win = HWND(hwnd as *mut core::ffi::c_void);
    force_foreground_window(hwnd_win);
    thread::sleep(Duration::from_millis(80));
    click_element_center(el);
    let _ = el.SetFocus();
    thread::sleep(Duration::from_millis(120));

    send_key_chord(VK_CONTROL, VIRTUAL_KEY(b'A' as u16));
    thread::sleep(Duration::from_millis(40));
    send_single_vk(VK_BACK);
    thread::sleep(Duration::from_millis(40));
    send_unicode_string(value);
    thread::sleep(Duration::from_millis(180));

    if is_password {
        return true;
    }
    if values_match_after_fill(value, &read_uia_input_value(el)) {
        return true;
    }

    // Last resort: ValuePattern / LegacyIAccessiblePattern after keyboard attempt
    if let Some(ref vp) = vp_opt {
        let _ = vp.SetValue(&BSTR::from(value));
    }
    if let Some(ref lp) = lp_opt {
        let _ = lp.SetValue(&BSTR::from(value));
    }
    thread::sleep(Duration::from_millis(150));
    values_match_after_fill(value, &read_uia_input_value(el))
}

unsafe fn navigate_via_address_bar(
    hwnd: isize,
    win: &IUIAutomationElement,
    conds: &LoginUiaConditions,
    url: &str,
) -> bool {
    let Ok(edits) = win.FindAll(TreeScope_Descendants, &conds.edit) else {
        return false;
    };
    let Ok(cnt) = edits.Length() else {
        return false;
    };
    for i in 0..cnt.min(10) {
        let Ok(ed) = edits.GetElement(i) else {
            continue;
        };
        let name = ed
            .CurrentName()
            .map(|b| normalize_page_text(&b.to_string()))
            .unwrap_or_default();
        if !(name.contains("address") || name.contains("alamat")) {
            continue;
        }
        if let Ok(vp) = ed.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) {
            let hwnd_win = HWND(hwnd as *mut core::ffi::c_void);
            let _ = ShowWindow(hwnd_win, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd_win);
            let _ = ed.SetFocus();
            let _ = vp.SetValue(&BSTR::from(url));
            thread::sleep(Duration::from_millis(80));
            send_single_vk(VK_RETURN);
            return true;
        }
    }
    false
}

fn is_google_title(title_lc: &str) -> bool {
    title_lc.contains("sign in")
        || title_lc.contains("gmail")
        || title_lc.contains("google")
        || title_lc.contains("masuk")
        || title_lc.contains("login")
}

fn find_new_chrome_window(existing_hwnds: &HashSet<isize>, timeout: Duration) -> Option<isize> {
    let start = Instant::now();
    let mut first_new: Option<(isize, Instant)> = None;

    while start.elapsed() < timeout {
        let wins = enum_visible_chrome_hwnds();
        for (hwnd, title) in &wins {
            if existing_hwnds.contains(hwnd) {
                continue;
            }
            let title_lc = normalize_page_text(title);
            if is_google_title(&title_lc) || title_lc.contains("chrome") {
                return Some(*hwnd);
            }
            if first_new.is_none() {
                first_new = Some((*hwnd, Instant::now()));
            }
        }
        if let Some((hwnd, seen_at)) = first_new {
            if seen_at.elapsed() >= Duration::from_millis(800) {
                return Some(hwnd);
            }
        }
        thread::sleep(Duration::from_millis(150));
    }
    first_new.map(|(h, _)| h)
}

struct CloseHwndOnDrop {
    hwnd: isize,
    enabled: bool,
}

impl Drop for CloseHwndOnDrop {
    fn drop(&mut self) {
        if self.enabled && self.hwnd != 0 {
            thread::sleep(Duration::from_millis(500));
            unsafe {
                let h = HWND(self.hwnd as *mut core::ffi::c_void);
                if IsWindow(Some(h)).as_bool() {
                    let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
        }
    }
}

struct CancelOtpCepatOnDrop {
    api_key: String,
    order_id: Option<String>,
    finished: bool,
}

impl Drop for CancelOtpCepatOnDrop {
    fn drop(&mut self) {
        if !self.finished {
            if let Some(ref oid) = self.order_id {
                if !self.api_key.trim().is_empty() && !oid.trim().is_empty() {
                    let _ = otpcepat_set_status(&self.api_key, oid, 2);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_auto_login_worker(
    mgr: Arc<AutoLoginState>,
    job_id: String,
    chrome_exe: PathBuf,
    user_data_override: String,
    directory: String,
    creds: AutoLoginCredentials,
    is_custom_dir: bool,
    extra_launch_args: String,
    options: AutoLoginOptions,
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
    let Ok(conds) = (unsafe { LoginUiaConditions::new(&uia) }) else {
        mgr.update_job(&job_id, "failed", "Gagal membuat kondisi UIA");
        return;
    };

    let continue_target = format!("https://mail.google.com/mail/?cb_login={job_id}");
    let login_url = format!(
        "https://accounts.google.com/ServiceLogin?service=mail&passive=true&continue={}",
        percent_encode_query(&continue_target)
    );

    // Port CDP khusus job ini agar solver reCAPTCHA bisa mengendalikan halaman login
    let cdp_port = if options.auto_solve_captcha {
        crate::recaptcha::choose_cdp_port()
    } else {
        0
    };

    let (existing_hwnds, initial_hwnd) = {
        let _gate = mgr.launch_gate.lock().unwrap_or_else(|e| e.into_inner());
        let before: HashSet<isize> = enum_visible_chrome_hwnds()
            .into_iter()
            .map(|(h, _)| h)
            .collect();

        let base_flags = "--new-window --force-renderer-accessibility --no-first-run --no-default-browser-check --disable-signin-promo";
        let mut combined_flags = if extra_launch_args.trim().is_empty() {
            base_flags.to_string()
        } else {
            format!("{base_flags} {}", extra_launch_args.trim())
        };
        if cdp_port != 0 {
            combined_flags.push_str(&format!(
                " --remote-debugging-port={cdp_port} --remote-allow-origins=*"
            ));
        }

        let spawn_res = if is_custom_dir {
            spawn_custom_profile(&chrome_exe, &directory, false, &combined_flags, &login_url)
        } else {
            spawn_standard_profile(
                &chrome_exe,
                &user_data_override,
                &directory,
                false,
                &combined_flags,
                &login_url,
            )
        };
        if let Err(err) = spawn_res {
            mgr.update_job(&job_id, "failed", err);
            return;
        }

        let captured = find_new_chrome_window(&before, Duration::from_secs(25));
        (before, captured)
    };

    let Some(mut target_hwnd) = initial_hwnd else {
        mgr.update_job(
            &job_id,
            "failed",
            "Jendela Chrome baru tidak terdeteksi dalam 25 detik",
        );
        return;
    };

    mgr.update_job(&job_id, "running", "Menunggu halaman login Google...");

    let timeout_secs = options.timeout_secs.clamp(45, 300);
    let mut deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let mut close_guard = CloseHwndOnDrop {
        hwnd: target_hwnd,
        enabled: options.close_window_on_finish,
    };
    let otp_cfg = mgr
        .store
        .data
        .lock()
        .map(|s| s.otpcepat_config.clone())
        .unwrap_or_default();
    let otp_effective_country = if otp_cfg.country_id.trim().is_empty()
        && !otp_cfg.service_tier.trim().eq_ignore_ascii_case("regular")
    {
        "6".to_string()
    } else {
        otp_cfg.country_id.trim().to_string()
    };
    let otp_ready = otp_cfg.auto_enabled
        && !otp_cfg.api_key.trim().is_empty()
        && !otp_effective_country.is_empty()
        && !otp_cfg.service_id.trim().is_empty();
    let mut otp_guard = CancelOtpCepatOnDrop {
        api_key: otp_cfg.api_key.clone(),
        order_id: None,
        finished: false,
    };
    let captcha_cfg = mgr
        .store
        .data
        .lock()
        .map(|s| s.captcha_config.clone())
        .unwrap_or_default();
    let captcha_keys = crate::recaptcha::deepgram_keys(&captcha_cfg.deepgram_api_key);
    let captcha_auto_enabled = options.auto_solve_captcha && captcha_cfg.auto_solve;
    let mut captcha_solve_attempts = 0u32;
    let mut captcha_uia_attempts = 0u32;
    let mut captcha_uia_clicked = false;
    let mut captcha_wait_rounds = 0u32;
    let mut active_otp_order: Option<(String, String, Instant)> = None;
    let mut sms_order_attempts = 0u32;
    let mut phone_refill_attempts = 0u32;
    let mut last_sms_poll_at = Instant::now() - Duration::from_secs(10);
    let mut sms_code_submitted = false;
    let mut received_sms_otp: Option<String> = None;
    let mut last_otp_error = String::new();
    let mut manual_handoff_mode = false;

    let mut email_fill_count = 0u32;
    let mut password_fill_count = 0u32;
    let mut totp_fill_count = 0u32;
    let mut clicked_try_another = 0u32;
    let mut qr_try_another_attempts = 0u32;
    let mut recovery_cancel_attempts = 0u32;
    let mut gds_skip_attempts = 0u32;
    let mut missing_window_since: Option<Instant> = None;
    let mut stale_window_since: Option<Instant> = None;
    let mut last_action_at = Instant::now() - Duration::from_secs(10);
    let mut last_diag_at = Instant::now() - Duration::from_secs(10);

    while Instant::now() < deadline {
        if mgr.is_cancelled(&job_id) {
            return;
        }

        let hwnd_raw = HWND(target_hwnd as *mut core::ffi::c_void);
        let win_alive = unsafe {
            IsWindow(Some(hwnd_raw)).as_bool() && IsWindowVisible(hwnd_raw).as_bool()
        };
        let win_opt = if win_alive {
            unsafe { uia.ElementFromHandle(hwnd_raw).ok() }
        } else {
            None
        };

        let Some(win) = win_opt else {
            // Handle Chrome FRE intro closing and spawning the main browser window
            if let Some(new_hwnd) = find_new_chrome_window(&existing_hwnds, Duration::from_millis(500)) {
                target_hwnd = new_hwnd;
                close_guard.hwnd = new_hwnd;
                missing_window_since = None;
                stale_window_since = None;
                continue;
            }
            let started_missing = *missing_window_since.get_or_insert_with(Instant::now);
            if started_missing.elapsed() >= Duration::from_secs(4) {
                mgr.update_job(&job_id, "cancelled", "Jendela Chrome ditutup sebelum login selesai");
                return;
            }
            thread::sleep(Duration::from_millis(400));
            continue;
        };
        missing_window_since = None;

        let win_title = unsafe {
            win.CurrentName()
                .map(|b| normalize_page_text(&b.to_string()))
                .unwrap_or_default()
        };
        let doc_res = unsafe { find_best_document(&win, &conds) };
        let (doc_opt, doc_url) = match doc_res {
            Some((d, u)) => (Some(d), u),
            None => (None, String::new()),
        };
        let cur_url_raw = unsafe { read_window_url(&win, &doc_url, &conds) };
        let cur_url = cur_url_raw.to_lowercase();
        let page_text = match &doc_opt {
            Some(doc) => unsafe { read_doc_text(doc, &conds) },
            None => String::new(),
        };

        let is_google_auth_page = cur_url.contains("accounts.google.com")
            || page_text.contains("continue to gmail")
            || page_text.contains("forgot email")
            || page_text.contains("lupa email")
            || page_text.contains("email or phone")
            || page_text.contains("email atau ponsel")
            || page_text.contains("enter your password")
            || page_text.contains("masukkan sandi")
            || page_text.contains("2-step verification")
            || page_text.contains("verifikasi 2 langkah")
            || page_text.contains("choose how you want to sign in")
            || page_text.contains("pilih cara anda ingin login")
            || win_title.contains("sign in")
            || win_title.contains("google accounts")
            || win_title.contains("akun google")
            || (win_title.contains("gmail") && !cur_url.contains("mail.google.com/mail"));

        // Dynamic window re-discovery if locked onto a non-Google / stale window (Win32-only scan)
        if !cur_url.contains("google.com")
            && !cur_url.contains("chrome://intro")
            && !is_google_auth_page
        {
            let stale_since = *stale_window_since.get_or_insert_with(Instant::now);
            if stale_since.elapsed() >= Duration::from_millis(3000) {
                let candidate = enum_visible_chrome_hwnds().into_iter().find(|(h, title)| {
                    *h != target_hwnd
                        && !existing_hwnds.contains(h)
                        && is_google_title(&normalize_page_text(title))
                });
                if let Some((better_hwnd, _)) = candidate {
                    target_hwnd = better_hwnd;
                    close_guard.hwnd = better_hwnd;
                    stale_window_since = None;
                    continue;
                }
            }
        } else {
            stale_window_since = None;
        }

        // Dismiss Chrome First-Run "Sign in to Chrome" prompt ONLY when not on Google auth / Gmail
        if !is_google_auth_page
            && !cur_url.contains("mail.google.com")
            && unsafe {
                click_exact_element(
                    &win,
                    &conds,
                    &[
                        "continue without an account",
                        "lanjutkan tanpa akun",
                        "use chrome without an account",
                        "gunakan chrome tanpa akun",
                    ],
                )
            }
        {
            mgr.update_job(&job_id, "running", "Melewati layar sambutan Chrome...");
            thread::sleep(Duration::from_millis(1500));
            continue;
        }

        // Success: Landed inside Gmail inbox
        if cur_url.contains("mail.google.com/mail")
            && !cur_url.contains("accounts.google.com")
            && !cur_url.contains("gds.google.com")
        {
            mgr.update_job(
                &job_id,
                "running",
                "Login Gmail berhasil! Menyinkronkan profil...",
            );
            thread::sleep(Duration::from_millis(2500));
            mgr.update_job(&job_id, "success", format!("Berhasil login ke Gmail ({})", creds.email));
            return;
        }

        // Manual handoff mode: once user takes over on phone entry (OTPCepat off), never click/type again
        if manual_handoff_mode {
            mgr.update_job(
                &job_id,
                "waiting_manual",
                "Mode manual aktif (verifikasi HP) — lanjutkan manual di Chrome sampai masuk Gmail",
            );
            thread::sleep(Duration::from_millis(1000));
            continue;
        }

        // CAPTCHA: coba auto-solve (centang + audio Deepgram) dulu; jika gagal -> fallback manual/skip
        let has_captcha = cur_url.contains("recaptcha")
            || cur_url.contains("captcha")
            || page_text.contains("i'm not a robot")
            || page_text.contains("saya bukan robot")
            || page_text.contains("confirm you're not a robot")
            || page_text.contains("konfirmasikan bahwa anda bukan robot")
            || page_text.contains("type the text you hear or see")
            || page_text.contains("ketik teks yang anda dengar atau lihat");
        if !has_captcha {
            // Reset status captcha begitu halaman berpindah (untuk captcha berikutnya)
            captcha_uia_clicked = false;
            captcha_uia_attempts = 0;
            captcha_wait_rounds = 0;
            captcha_solve_attempts = 0;
        }
        if has_captcha {
            let captcha_root = doc_opt.as_ref().unwrap_or(&win);

            // 1) CEPAT: centang checkbox "I'm not a robot" langsung via UI Automation
            //    (tanpa menunggu probe CDP yang bisa makan beberapa detik)
            if captcha_auto_enabled && !captcha_uia_clicked && captcha_uia_attempts < 2 {
                if unsafe { is_recaptcha_checked(&win, &conds) } {
                    captcha_uia_clicked = true;
                } else {
                    captcha_uia_attempts += 1;
                    mgr.update_job(
                        &job_id,
                        "running",
                        format!(
                            "reCAPTCHA terdeteksi — mencentang checkbox ({captcha_uia_attempts}/2)..."
                        ),
                    );
                    let clicked = unsafe {
                        uia_try_click_recaptcha(&win, &conds, target_hwnd, &mut |msg| {
                            mgr.logger.log("info", "login", format!("[{job_id}] {msg}"));
                        })
                    };
                    if clicked {
                        captcha_uia_clicked = true;
                        thread::sleep(Duration::from_millis(2000));
                        let _ = unsafe {
                            click_exact_element(
                                captcha_root,
                                &conds,
                                &["next", "selanjutnya", "berikutnya"],
                            )
                        };
                        thread::sleep(Duration::from_millis(700));
                        continue;
                    }
                    thread::sleep(Duration::from_millis(400));
                }
            }

            // 2) CDP solver: selesaikan challenge gambar/audio (atau klik checkbox bila UIA gagal)
            if captcha_auto_enabled && captcha_solve_attempts < 2 && cdp_port != 0 {
                captcha_solve_attempts += 1;
                mgr.update_job(
                    &job_id,
                    "running",
                    format!(
                        "reCAPTCHA — menyelesaikan challenge otomatis ({captcha_solve_attempts}/2)..."
                    ),
                );
                let solved = {
                    let logger = Arc::clone(&mgr.logger);
                    let jid = job_id.clone();
                    crate::recaptcha::solve_recaptcha(
                        cdp_port,
                        &job_id,
                        &captcha_keys,
                        &mut |msg| {
                            logger.log("info", "login", format!("[{jid}] {msg}"));
                        },
                    )
                };
                if solved {
                    mgr.update_job(
                        &job_id,
                        "running",
                        "reCAPTCHA selesai otomatis — melanjutkan login...",
                    );
                    last_action_at = Instant::now();
                    thread::sleep(Duration::from_millis(2000));
                    continue;
                }
                mgr.logger.warn(
                    "login",
                    format!(
                        "[{job_id}] Auto-solve reCAPTCHA gagal (percobaan {captcha_solve_attempts}/2)"
                    ),
                );
            }

            // 3) Checkbox sudah dicentang tapi URL masih di halaman captcha → tunggu transisi / klik Next
            if captcha_auto_enabled && captcha_uia_clicked && captcha_wait_rounds < 4 {
                captcha_wait_rounds += 1;
                let _ = unsafe {
                    click_exact_element(
                        captcha_root,
                        &conds,
                        &["next", "selanjutnya", "berikutnya"],
                    )
                };
                mgr.update_job(&job_id, "running", "Menunggu reCAPTCHA selesai...");
                thread::sleep(Duration::from_millis(1500));
                continue;
            }

            if options.auto_skip_manual {
                mgr.update_job(
                    &job_id,
                    "needs_manual",
                    "CAPTCHA terdeteksi — dilewati (Bulk auto-skip)",
                );
                return;
            }
            mgr.update_job(
                &job_id,
                "waiting_manual",
                "CAPTCHA terdeteksi — selesaikan manual di Chrome, auto-login lanjut otomatis",
            );
            thread::sleep(Duration::from_millis(1500));
            continue;
        }

        // Terminal auth failures
        if [
            "couldn't find your google account",
            "couldn't find this account",
            "tidak dapat menemukan akun google anda",
            "tidak dapat menemukan akun ini",
            "enter a valid email",
            "masukkan email atau nomor telepon yang valid",
        ]
        .iter()
        .any(|p| page_text.contains(p))
        {
            mgr.update_job(&job_id, "failed", "Akun Google tidak ditemukan");
            return;
        }

        if [
            "wrong password",
            "sandi salah",
            "password was changed",
            "sandi diubah",
        ]
        .iter()
        .any(|p| page_text.contains(p))
        {
            mgr.update_job(&job_id, "failed", "Password salah");
            return;
        }

        if [
            "account has been disabled",
            "akun anda telah dinonaktifkan",
        ]
        .iter()
        .any(|p| page_text.contains(p))
        {
            mgr.update_job(&job_id, "failed", "Akun dinonaktifkan oleh Google");
            return;
        }

        let phone_id_present = unsafe {
            find_visible_element_by_cond(&doc_opt, &win, &conds.phone_number_id).is_some()
        };
        let sms_pin_id_present = unsafe {
            find_visible_element_by_cond(&doc_opt, &win, &conds.sms_pin_id).is_some()
        };

        // Post-login prompt 1: Recovery Info ("Make sure that you can always sign in")
        if let Some(doc) = doc_opt.as_ref() {
            if page_text.contains("make sure that you can always sign in")
                || page_text.contains("pastikan anda selalu dapat login")
                || page_text.contains("recovery info")
                || page_text.contains("simplify your sign-in")
                || page_text.contains("create a passkey")
                || page_text.contains("protect your account")
            {
                recovery_cancel_attempts += 1;
                mgr.update_job(&job_id, "running", "Melewati prompt info pemulihan / passkey...");
                if recovery_cancel_attempts <= 2
                    && unsafe {
                        click_exact_element(
                            doc,
                            &conds,
                            &[
                                "cancel",
                                "batal",
                                "not now",
                                "lain kali",
                                "bukan sekarang",
                                "skip",
                                "lewati",
                            ],
                        )
                    }
                {
                    thread::sleep(Duration::from_millis(2200));
                    continue;
                }
                if unsafe {
                    navigate_via_address_bar(target_hwnd, &win, &conds, "https://mail.google.com/mail/")
                } {
                    thread::sleep(Duration::from_millis(2800));
                    continue;
                }
            }

            // Post-login prompt 2: Set home address (gds.google.com) / speedbump (never intercept IDV phone verification)
            if should_skip_speedbump(&cur_url, &page_text, phone_id_present || sms_pin_id_present) {
                gds_skip_attempts += 1;
                mgr.update_job(&job_id, "running", "Melewati prompt alamat / speedbump Google...");
                if gds_skip_attempts <= 2
                    && unsafe {
                        click_exact_element(
                            doc,
                            &conds,
                            &[
                                "skip",
                                "lewati",
                                "not now",
                                "lain kali",
                                "bukan sekarang",
                                "cancel",
                                "batal",
                                "no thanks",
                                "tidak, terima kasih",
                            ],
                        )
                    }
                {
                    thread::sleep(Duration::from_millis(2200));
                    continue;
                }
                if unsafe {
                    navigate_via_address_bar(target_hwnd, &win, &conds, "https://mail.google.com/mail/")
                } {
                    thread::sleep(Duration::from_millis(2800));
                    continue;
                }
            }
        }

        let click_root = doc_opt.as_ref().unwrap_or(&win);

        // Strict Phone Entry vs SMS OTP vs 2FA Authenticator (TOTP) classification
        let challenge_kind = resolve_google_challenge_kind(
            &cur_url,
            &page_text,
            phone_id_present,
            sms_pin_id_present,
        );
        let is_qr_verify_page = challenge_kind == GoogleChallengeKind::QrVerify;
        let is_phone_entry_page = challenge_kind == GoogleChallengeKind::PhoneEntry;
        let is_sms_code_page = challenge_kind == GoogleChallengeKind::SmsCode;
        let is_totp_page = challenge_kind == GoogleChallengeKind::Totp;

        if is_qr_verify_page
            && qr_try_another_attempts < 2
            && active_otp_order.is_none()
        {
            if unsafe {
                click_contains_element(click_root, &conds, &["try another way", "coba cara lain"])
            } {
                qr_try_another_attempts += 1;
                mgr.update_job(
                    &job_id,
                    "running",
                    format!(
                        "Verifikasi QR terdeteksi — klik 'Try another way' ({qr_try_another_attempts}/2) untuk beralih ke verifikasi HP/2FA..."
                    ),
                );
                last_action_at = Instant::now();
                thread::sleep(Duration::from_millis(3000));
                continue;
            }
        }

        // OTPCepat off: once on phone entry (or bound SMS after TOTP / without TOTP), stop all automation and wait for Gmail
        if should_enter_manual_phone_handoff(
            otp_ready,
            challenge_kind,
            phone_id_present,
            sms_pin_id_present,
            !creds.totp_secret.is_empty(),
            totp_fill_count,
        ) {
            if options.auto_skip_manual {
                mgr.update_job(
                    &job_id,
                    "needs_manual",
                    "Halaman verifikasi HP terdeteksi (OTPCepat nonaktif) — ditandai Perlu Verif QR",
                );
                return;
            }
            manual_handoff_mode = true;
            deadline = deadline.max(Instant::now() + Duration::from_secs(300));
            mgr.logger.info(
                "login",
                format!(
                    "[{job_id}] Masuk mode manual di halaman verifikasi HP (OTPCepat nonaktif) — tidak ada klik otomatis lagi sampai masuk Gmail"
                ),
            );
            mgr.update_job(
                &job_id,
                "waiting_manual",
                "Mode manual aktif (verifikasi HP) — lanjutkan manual di Chrome sampai masuk Gmail",
            );
            thread::sleep(Duration::from_millis(1000));
            continue;
        }

        // OTPCepat Auto-SMS Flow (only when configured & enabled)
        if otp_ready {
            // Case 1: Google rejected the ordered phone number -> cancel & allow retry
            if let Some((oid, _num, _ordered_at)) = active_otp_order.as_ref() {
                let always_rejected = [
                    "cannot be used for verification",
                    "can't be used for verification",
                    "tidak dapat digunakan untuk verifikasi",
                    "too many times",
                    "terlalu sering",
                    "invalid phone number",
                    "nomor telepon tidak valid",
                    "nomor tidak valid",
                ]
                .iter()
                .any(|p| page_text.contains(p));
                let phone_screen_rejected = (is_phone_entry_page || phone_id_present)
                    && [
                        "problem sending",
                        "masalah saat mengirim",
                        "cannot be used",
                        "tidak dapat digunakan",
                        "tidak bisa digunakan",
                        "try a different number",
                        "coba nomor lain",
                    ]
                    .iter()
                    .any(|p| page_text.contains(p));
                if always_rejected || phone_screen_rejected {
                    let cancel_id = oid.clone();
                    last_otp_error = "nomor ditolak Google".to_string();
                    mgr.logger.warn(
                        "login",
                        format!("[{job_id}] Nomor OTPCepat (order={cancel_id}) ditolak Google — membatalkan & coba ulang"),
                    );
                    if let Err(e) = otpcepat_set_status(&otp_cfg.api_key, &cancel_id, 2) {
                        mgr.logger.warn(
                            "login",
                            format!("[{job_id}] Gagal cancel order OTPCepat ({cancel_id}): {e}"),
                        );
                    }
                    otp_guard.order_id = None;
                    active_otp_order = None;
                    phone_refill_attempts = 0;
                    sms_code_submitted = false;
                    received_sms_otp = None;
                    mgr.update_job(
                        &job_id,
                        "running",
                        "Nomor OTPCepat ditolak Google — order dibatalkan (refund), mencoba nomor baru...",
                    );
                    thread::sleep(Duration::from_millis(1200));
                    continue;
                }
            }

            // Case 2: Active OTPCepat order waiting on SMS code input screen or transition
            if let Some((oid, num, ordered_at)) = active_otp_order.clone() {
                if should_poll_active_otp(
                    sms_code_submitted,
                    challenge_kind,
                    sms_pin_id_present,
                    &cur_url,
                    &page_text,
                ) {
                    if let Some(code) = received_sms_otp.clone() {
                        let code_ed_opt = unsafe { find_sms_code_edit(&doc_opt, &win, &conds) };
                        if let Some(code_ed) = code_ed_opt {
                            mgr.update_job(
                                &job_id,
                                "running",
                                format!("OTP SMS OTPCepat diterima ({code}) — mengisi kode..."),
                            );
                            unsafe {
                                let mut ok =
                                    fill_uia_input(target_hwnd, &code_ed, &code, false, true);
                                if !ok {
                                    ok = fill_uia_input(target_hwnd, &code_ed, &code, false, false);
                                }
                                if ok
                                    && !click_exact_element(
                                        click_root,
                                        &conds,
                                        &["next", "verify", "selanjutnya", "berikutnya", "verifikasi"],
                                    )
                                {
                                    let _ = code_ed.SetFocus();
                                    send_single_vk(VK_RETURN);
                                }
                            }
                            let _ = otpcepat_set_status(&otp_cfg.api_key, &oid, 4);
                            otp_guard.finished = true;
                            otp_guard.order_id = None;
                            sms_code_submitted = true;
                            received_sms_otp = None;
                            active_otp_order = None;
                            phone_refill_attempts = 0;
                            last_action_at = Instant::now();
                            thread::sleep(Duration::from_millis(3200));
                            continue;
                        }
                    }
                    if ordered_at.elapsed() >= Duration::from_secs(90) {
                        last_otp_error = "timeout 90d menunggu SMS".to_string();
                        if let Err(e) = otpcepat_set_status(&otp_cfg.api_key, &oid, 2) {
                            mgr.logger.warn(
                                "login",
                                format!("[{job_id}] Gagal cancel order OTPCepat ({oid}) saat timeout: {e}"),
                            );
                        }
                        otp_guard.order_id = None;
                        active_otp_order = None;
                        received_sms_otp = None;
                        phone_refill_attempts = 0;
                        mgr.update_job(
                            &job_id,
                            "running",
                            "SMS OTPCepat timeout (90d) — order dibatalkan (refund)",
                        );
                        thread::sleep(Duration::from_millis(1000));
                        continue;
                    }
                    if last_sms_poll_at.elapsed() >= Duration::from_secs(3) {
                        last_sms_poll_at = Instant::now();
                        match otpcepat_get_status(&otp_cfg.api_key, &oid) {
                            Ok(st) if st.received && !st.otp_code.is_empty() => {
                                received_sms_otp = Some(st.otp_code.clone());
                                let code_ed_opt = unsafe { find_sms_code_edit(&doc_opt, &win, &conds) };
                                if let Some(code_ed) = code_ed_opt {
                                    mgr.update_job(
                                        &job_id,
                                        "running",
                                        format!("OTP SMS OTPCepat diterima ({}) — mengisi kode...", st.otp_code),
                                    );
                                    unsafe {
                                        let mut ok = fill_uia_input(target_hwnd, &code_ed, &st.otp_code, false, true);
                                        if !ok {
                                            ok = fill_uia_input(target_hwnd, &code_ed, &st.otp_code, false, false);
                                        }
                                        if ok
                                            && !click_exact_element(
                                                click_root,
                                                &conds,
                                                &["next", "verify", "selanjutnya", "berikutnya", "verifikasi"],
                                            )
                                        {
                                            let _ = code_ed.SetFocus();
                                            send_single_vk(VK_RETURN);
                                        }
                                    }
                                    let _ = otpcepat_set_status(&otp_cfg.api_key, &oid, 4);
                                    otp_guard.finished = true;
                                    otp_guard.order_id = None;
                                    sms_code_submitted = true;
                                    received_sms_otp = None;
                                    active_otp_order = None;
                                    phone_refill_attempts = 0;
                                    last_action_at = Instant::now();
                                    thread::sleep(Duration::from_millis(3200));
                                    continue;
                                }
                                mgr.update_job(
                                    &job_id,
                                    "running",
                                    format!("OTP SMS OTPCepat diterima ({}) — menunggu kolom kode aktif...", st.otp_code),
                                );
                            }
                            Ok(st) if is_otpcepat_order_terminated(&st.status) => {
                                last_otp_error =
                                    format!("order dibatalkan/kedaluwarsa ({})", st.status);
                                mgr.logger.warn(
                                    "login",
                                    format!(
                                        "[{job_id}] Order OTPCepat ({num}, id={oid}) dihentikan: {}",
                                        st.status
                                    ),
                                );
                                otp_guard.order_id = None;
                                active_otp_order = None;
                                received_sms_otp = None;
                                phone_refill_attempts = 0;
                                mgr.update_job(
                                    &job_id,
                                    "running",
                                    format!(
                                        "Order OTPCepat ({num}) dibatalkan/kedaluwarsa ({}) — mengecek ulang...",
                                        st.status
                                    ),
                                );
                                thread::sleep(Duration::from_millis(1000));
                                continue;
                            }
                            Ok(_) => {
                                let rem = 90u64.saturating_sub(ordered_at.elapsed().as_secs());
                                mgr.update_job(
                                    &job_id,
                                    "running",
                                    format!("Menunggu SMS OTP masuk ke {num} (sisa {rem}d)..."),
                                );
                            }
                            Err(e) => {
                                mgr.logger.warn(
                                    "login",
                                    format!("[{job_id}] Gagal cek status OTPCepat: {e}"),
                                );
                            }
                        }
                    }
                    thread::sleep(Duration::from_millis(800));
                    continue;
                }
            }

            // Case 3: Google asks for a new phone number -> order number from OTPCepat (or refill once if still on PhoneEntry)
            if is_phone_entry_page {
                if active_otp_order.is_none() && sms_order_attempts < 2 {
                    let phone_ed_opt = unsafe { find_phone_edit(&doc_opt, &win, &conds) };
                    if let Some(phone_ed) = phone_ed_opt {
                        let col_name = unsafe {
                            phone_ed
                                .CurrentName()
                                .map(|b| b.to_string())
                                .unwrap_or_default()
                        };
                        sms_order_attempts += 1;
                        mgr.update_job(
                            &job_id,
                            "running",
                            format!("Memesan nomor SMS dari OTPCepat ({sms_order_attempts}/2)..."),
                        );
                        match otpcepat_create_order(
                            &otp_cfg.api_key,
                            &otp_effective_country,
                            &otp_cfg.service_id,
                            &otp_cfg.operator_id,
                        ) {
                            Ok(order) => {
                                let formatted = format_phone_for_google(&order.number);
                                otp_guard.order_id = Some(order.order_id.clone());
                                otp_guard.finished = false;
                                phone_refill_attempts = 0;
                                sms_code_submitted = false;
                                received_sms_otp = None;
                                active_otp_order =
                                    Some((order.order_id, order.number.clone(), Instant::now()));
                                last_sms_poll_at = Instant::now();
                                // Re-acquire phoneNumberId fresh after blocking OTPCepat HTTP call
                                let live_phone_ed = unsafe { find_phone_edit(&doc_opt, &win, &conds) }
                                    .unwrap_or(phone_ed);
                                let auto_id = unsafe {
                                    live_phone_ed
                                        .CurrentAutomationId()
                                        .map(|b| b.to_string())
                                        .unwrap_or_default()
                                };
                                let filled_kb = unsafe {
                                    fill_uia_input(target_hwnd, &live_phone_ed, &formatted, false, true)
                                };
                                let filled_vp = if !filled_kb {
                                    unsafe {
                                        fill_uia_input(target_hwnd, &live_phone_ed, &formatted, false, false)
                                    }
                                } else {
                                    false
                                };
                                let ok = filled_kb || filled_vp;
                                let rb = unsafe { read_uia_input_value(&live_phone_ed) };
                                mgr.logger.info(
                                    "login",
                                    format!(
                                        "[{job_id}] Isi nomor OTPCepat ({formatted}) ke id='{auto_id}' name='{col_name}': ok={ok}, readback='{rb}'"
                                    ),
                                );
                                if ok {
                                    unsafe {
                                        if !click_exact_element(
                                            click_root,
                                            &conds,
                                            &[
                                                "next",
                                                "get code",
                                                "send",
                                                "selanjutnya",
                                                "berikutnya",
                                                "dapatkan kode",
                                                "kirim",
                                            ],
                                        ) {
                                            let _ = live_phone_ed.SetFocus();
                                            send_single_vk(VK_RETURN);
                                        }
                                    }
                                    mgr.update_job(
                                        &job_id,
                                        "running",
                                        format!(
                                            "Nomor OTPCepat ({}) dimasukkan — menunggu SMS OTP...",
                                            order.number
                                        ),
                                    );
                                    last_action_at = Instant::now();
                                    thread::sleep(Duration::from_millis(3200));
                                } else {
                                    mgr.update_job(
                                        &job_id,
                                        "running",
                                        format!(
                                            "Nomor OTPCepat ({}) gagal terbaca di kolom '{col_name}' — mencoba isi ulang...",
                                            order.number
                                        ),
                                    );
                                    last_action_at = Instant::now();
                                    thread::sleep(Duration::from_millis(1500));
                                }
                                continue;
                            }
                            Err(e) => {
                                last_otp_error = e.clone();
                                if is_ambiguous_order_error(&e) {
                                    // Avoid firing a duplicate get_order that could double-book balance on OTPCepat
                                    sms_order_attempts = 2;
                                }
                                mgr.logger.warn(
                                    "login",
                                    format!("[{job_id}] Order OTPCepat gagal: {e}"),
                                );
                                mgr.update_job(
                                    &job_id,
                                    "running",
                                    format!("Order OTPCepat gagal ({sms_order_attempts}/2): {e}"),
                                );
                                thread::sleep(Duration::from_millis(3500));
                                continue;
                            }
                        }
                    } else {
                        if last_diag_at.elapsed() >= Duration::from_secs(3) {
                            mgr.update_job(
                                &job_id,
                                "running",
                                "Halaman verifikasi HP terdeteksi — menunggu kolom nomor HP aktif...",
                            );
                            last_diag_at = Instant::now();
                        }
                        thread::sleep(Duration::from_millis(700));
                        continue;
                    }
                } else if let Some((oid, num, ordered_at)) = active_otp_order.clone() {
                    if ordered_at.elapsed() >= Duration::from_secs(90) {
                        last_otp_error = "halaman nomor HP tidak berpindah 90d".to_string();
                        if let Err(e) = otpcepat_set_status(&otp_cfg.api_key, &oid, 2) {
                            mgr.logger.warn(
                                "login",
                                format!("[{job_id}] Gagal cancel order OTPCepat ({oid}) di PhoneEntry timeout: {e}"),
                            );
                        }
                        otp_guard.order_id = None;
                        active_otp_order = None;
                        received_sms_otp = None;
                        phone_refill_attempts = 0;
                        mgr.update_job(
                            &job_id,
                            "running",
                            "Halaman nomor HP tidak berpindah (90d) — order OTPCepat dibatalkan (refund)",
                        );
                        thread::sleep(Duration::from_millis(1000));
                        continue;
                    }
                    if ordered_at.elapsed() >= Duration::from_secs(4) && phone_refill_attempts < 2 {
                        let phone_ed_opt = unsafe { find_phone_edit(&doc_opt, &win, &conds) };
                        if let Some(phone_ed) = phone_ed_opt {
                            let formatted = format_phone_for_google(&num);
                            let auto_id = unsafe {
                                phone_ed
                                    .CurrentAutomationId()
                                    .map(|b| b.to_string())
                                    .unwrap_or_default()
                            };
                            phone_refill_attempts += 1;
                            let ok = unsafe {
                                fill_uia_input(target_hwnd, &phone_ed, &formatted, false, true)
                            };
                            let rb = unsafe { read_uia_input_value(&phone_ed) };
                            mgr.logger.info(
                                "login",
                                format!(
                                    "[{job_id}] Refill nomor OTPCepat ({formatted}) #{phone_refill_attempts} ke id='{auto_id}': ok={ok}, readback='{rb}'"
                                ),
                            );
                            if ok {
                                unsafe {
                                    if !click_exact_element(
                                        click_root,
                                        &conds,
                                        &[
                                            "next",
                                            "get code",
                                            "send",
                                            "selanjutnya",
                                            "berikutnya",
                                            "dapatkan kode",
                                            "kirim",
                                        ],
                                    ) {
                                        let _ = phone_ed.SetFocus();
                                        send_single_vk(VK_RETURN);
                                    }
                                }
                            }
                            mgr.update_job(
                                &job_id,
                                "running",
                                format!("Mengisi ulang nomor OTPCepat ({num}) — menunggu halaman OTP..."),
                            );
                            last_action_at = Instant::now();
                            thread::sleep(Duration::from_millis(3000));
                            continue;
                        }
                    }
                    thread::sleep(Duration::from_millis(800));
                    continue;
                } else {
                    let detail = if last_otp_error.is_empty() {
                        "ditolak/gagal".to_string()
                    } else {
                        last_otp_error.clone()
                    };
                    if options.auto_skip_manual {
                        mgr.update_job(
                            &job_id,
                            "needs_manual",
                            format!("OTPCepat gagal 2/2 ({detail}) — ditandai Perlu Verif QR"),
                        );
                        return;
                    }
                    mgr.update_job(
                        &job_id,
                        "waiting_manual",
                        format!("OTPCepat gagal 2/2 ({detail}) — selesaikan manual di Chrome"),
                    );
                    thread::sleep(Duration::from_millis(1500));
                    continue;
                }
            }
        }

        // Check if a TOTP input field is visible — STRICTLY never on SMS OTP pages!
        let totp_edit_opt = if is_totp_page {
            match &doc_opt {
                Some(doc) => unsafe {
                    find_doc_edit(
                        doc,
                        &conds,
                        false,
                        &[
                            "code",
                            "kode",
                            "pin",
                            "digit",
                            "authenticator",
                            "verification",
                            "verifikasi",
                        ],
                    )
                },
                None => unsafe {
                    find_win_auth_edit(
                        &win,
                        &conds,
                        false,
                        &[
                            "code",
                            "kode",
                            "pin",
                            "digit",
                            "authenticator",
                            "verification",
                            "verifikasi",
                        ],
                    )
                },
            }
        } else {
            None
        };

        // PRIORITY 1: 2-Step Verification Selection Screen
        let is_selection_screen = cur_url.contains("/challenge/selection")
            || page_text.contains("choose how you want to sign in")
            || page_text.contains("pilih cara anda ingin login")
            || (page_text.contains("google authenticator")
                && (page_text.contains("2-step verification")
                    || page_text.contains("verifikasi 2 langkah"))
                && totp_edit_opt.is_none());
        if is_selection_screen && !creds.totp_secret.is_empty() {
            mgr.update_job(&job_id, "running", "Memilih metode Google Authenticator...");
            if unsafe {
                click_contains_element(click_root, &conds, &["google authenticator", "authenticator"])
            } {
                last_action_at = Instant::now();
                thread::sleep(Duration::from_millis(3000));
                continue;
            }
        }

        // PRIORITY 2: 2FA TOTP Input
        if let Some(totp_edit) = totp_edit_opt {
            if creds.totp_secret.is_empty() {
                if options.auto_skip_manual {
                    mgr.update_job(
                        &job_id,
                        "needs_manual",
                        "Diminta kode 2FA tanpa secret — dilewati (Bulk auto-skip)",
                    );
                    return;
                }
                mgr.update_job(
                    &job_id,
                    "waiting_manual",
                    "Diminta kode 2FA tapi TOTP secret tidak diisi — masukkan manual di Chrome",
                );
                thread::sleep(Duration::from_millis(1500));
                continue;
            }
            if totp_fill_count < 4 && last_action_at.elapsed() >= Duration::from_millis(3500) {
                let Some((mut code, mut rem)) = generate_totp_now(&creds.totp_secret) else {
                    mgr.update_job(&job_id, "failed", "Format TOTP secret tidak valid (harus Base32)");
                    return;
                };
                if rem <= 4 {
                    mgr.update_job(
                        &job_id,
                        "running",
                        format!("Menunggu kode TOTP baru ({rem}d)..."),
                    );
                    thread::sleep(Duration::from_secs(rem + 1));
                    if let Some((next_code, next_rem)) = generate_totp_now(&creds.totp_secret) {
                        code = next_code;
                        rem = next_rem;
                    }
                }
                totp_fill_count += 1;
                mgr.update_job(
                    &job_id,
                    "running",
                    format!("Memasukkan kode TOTP ({totp_fill_count}/4, sisa {rem}d)..."),
                );
                unsafe {
                    fill_uia_input(target_hwnd, &totp_edit, &code, false, totp_fill_count > 1);
                    if !click_exact_element(
                        click_root,
                        &conds,
                        &["next", "selanjutnya", "berikutnya", "verify", "verifikasi"],
                    ) {
                        let _ = totp_edit.SetFocus();
                        send_single_vk(VK_RETURN);
                    }
                }
                last_action_at = Instant::now();
                thread::sleep(Duration::from_millis(3500));
                continue;
            }
        }

        // PRIORITY 3: "Try another way" / "Coba cara lain"
        if should_click_try_another_way(
            !creds.totp_secret.is_empty(),
            clicked_try_another,
            &cur_url,
            &page_text,
            challenge_kind,
            otp_ready,
            active_otp_order.is_some(),
        ) {
            if unsafe {
                click_contains_element(click_root, &conds, &["try another way", "coba cara lain"])
            } {
                clicked_try_another += 1;
                mgr.update_job(
                    &job_id,
                    "running",
                    format!("Mengklik 'Try another way' ({clicked_try_another}/2)..."),
                );
                last_action_at = Instant::now();
                thread::sleep(Duration::from_millis(3000));
                continue;
            }
        }

        // PRIORITY 4: Password Input (check before Email so password screens are never confused with email)
        let pw_edit_opt = if is_google_auth_page || cur_url.contains("/challenge/pwd") {
            match &doc_opt {
                Some(doc) => unsafe {
                    find_doc_edit(doc, &conds, true, &["password", "sandi", "kata sandi"])
                },
                None => unsafe {
                    find_win_auth_edit(&win, &conds, true, &["password", "sandi", "kata sandi"])
                },
            }
        } else {
            None
        };

        if let Some(pw_edit) = pw_edit_opt {
            if password_fill_count < 3 && last_action_at.elapsed() >= Duration::from_millis(3500) {
                password_fill_count += 1;
                mgr.update_job(
                    &job_id,
                    "running",
                    format!("Mengisi password ({password_fill_count}/3)..."),
                );
                unsafe {
                    fill_uia_input(
                        target_hwnd,
                        &pw_edit,
                        &creds.password,
                        true,
                        password_fill_count > 1,
                    );
                    if !click_exact_element(
                        click_root,
                        &conds,
                        &["next", "selanjutnya", "berikutnya"],
                    ) {
                        let _ = pw_edit.SetFocus();
                        send_single_vk(VK_RETURN);
                    }
                }
                last_action_at = Instant::now();
                thread::sleep(Duration::from_millis(3500));
                continue;
            }
        } else if is_google_auth_page
            && !cur_url.contains("/challenge/")
            && email_fill_count < 3
            && last_action_at.elapsed() >= Duration::from_millis(3500)
        {
            // PRIORITY 5: Email Input
            let email_edit_opt = match &doc_opt {
                Some(doc) => unsafe {
                    find_doc_edit(
                        doc,
                        &conds,
                        false,
                        &["email", "phone", "ponsel", "nomor", "identifier"],
                    )
                },
                None => unsafe {
                    find_win_auth_edit(
                        &win,
                        &conds,
                        false,
                        &["email", "phone", "ponsel", "nomor", "identifier"],
                    )
                },
            };
            if let Some(email_edit) = email_edit_opt {
                email_fill_count += 1;
                mgr.update_job(
                    &job_id,
                    "running",
                    format!("Mengisi email ({email_fill_count}/3)..."),
                );
                unsafe {
                    fill_uia_input(
                        target_hwnd,
                        &email_edit,
                        &creds.email,
                        false,
                        email_fill_count > 1,
                    );
                    if !click_exact_element(
                        click_root,
                        &conds,
                        &["next", "selanjutnya", "berikutnya"],
                    ) {
                        let _ = email_edit.SetFocus();
                        send_single_vk(VK_RETURN);
                    }
                }
                last_action_at = Instant::now();
                thread::sleep(Duration::from_millis(3000));
                continue;
            }
        }

        // Bound SMS OTP screen (like "was just sent to 0852-xxxx") -> NEVER enter TOTP here
        if is_sms_code_page && active_otp_order.is_none() {
            if options.auto_skip_manual {
                mgr.update_job(
                    &job_id,
                    "needs_manual",
                    "Google meminta verifikasi SMS ke nomor tertaut (bukan 2FA) — ditandai Perlu Verif",
                );
                return;
            }
            mgr.update_job(
                &job_id,
                "waiting_manual",
                "Google meminta verifikasi SMS (bukan 2FA) — selesaikan manual di Chrome",
            );
            thread::sleep(Duration::from_millis(1500));
            continue;
        }

        // Verification / Phone / QR challenge -> wait for manual intervention instead of failing
        let needs_manual_verify = cur_url.contains("/signin/rejected")
            || [
                "something unusual about your activity",
                "aktivitas yang tidak biasa",
                "verify your identity",
                "verifikasi identitas anda",
                "confirm your recovery phone number",
                "konfirmasikan nomor telepon pemulihan",
                "scan the qr code",
                "pindai kode qr",
                "scan qr",
                "qr code",
                "kode qr",
                "tap yes on your phone",
                "ketuk ya di ponsel",
                "check your phone",
                "periksa ponsel anda",
                "enter a phone number",
                "masukkan nomor telepon",
                "couldn't sign you in",
                "google couldn't verify this account",
                "tidak dapat memverifikasi bahwa akun ini milik",
                "too many failed attempts",
            ]
            .iter()
            .any(|p| page_text.contains(p));
        if needs_manual_verify {
            if is_hard_manual_rejection(&cur_url, &page_text) {
                if let Some((oid, _num, _)) = active_otp_order.take() {
                    let _ = otpcepat_set_status(&otp_cfg.api_key, &oid, 2);
                    otp_guard.order_id = None;
                    received_sms_otp = None;
                }
            }
            if last_diag_at.elapsed() >= Duration::from_secs(5) {
                let text_preview: String = page_text.chars().take(120).collect();
                mgr.logger.info(
                    "login",
                    format!(
                        "[{job_id}] Fallback manual: url='{cur_url_raw}' kind={challenge_kind:?} phone_id={phone_id_present} sms_pin_id={sms_pin_id_present} active_otp={} attempts={sms_order_attempts} text='{text_preview}'",
                        active_otp_order.is_some()
                    ),
                );
                last_diag_at = Instant::now();
            }
            if options.auto_skip_manual {
                mgr.update_job(
                    &job_id,
                    "needs_manual",
                    "Google meminta verifikasi QR / HP — ditandai Perlu Verif QR",
                );
                return;
            }
            mgr.update_job(
                &job_id,
                "waiting_manual",
                "Google meminta verifikasi tambahan (QR/HP) — selesaikan manual di Chrome",
            );
            thread::sleep(Duration::from_millis(1500));
            continue;
        }

        // General post-auth consent / dismiss buttons (not on credential entry pages)
        let on_auth_input_page = cur_url.contains("/identifier")
            || cur_url.contains("/challenge/pwd")
            || cur_url.contains("/challenge/totp")
            || cur_url.contains("/challenge/selection");
        if !on_auth_input_page
            && doc_opt.is_some()
            && unsafe {
                click_exact_element(
                    click_root,
                    &conds,
                    &[
                        "i agree",
                        "saya setuju",
                        "confirm",
                        "konfirmasi",
                        "done",
                        "selesai",
                        "continue",
                        "lanjutkan",
                        "not now",
                        "lain kali",
                        "skip",
                        "lewati",
                    ],
                )
            }
        {
            mgr.update_job(&job_id, "running", "Menyetujui / melewati dialog Google...");
            thread::sleep(Duration::from_millis(2500));
            continue;
        }

        if last_diag_at.elapsed() >= Duration::from_secs(3) {
            let short_url: String = if cur_url_raw.is_empty() {
                "-".to_string()
            } else {
                cur_url_raw.chars().take(48).collect()
            };
            let has_doc = if doc_opt.is_some() { "ya" } else { "tidak" };
            mgr.update_job(
                &job_id,
                "running",
                format!("Menunggu kolom login (url: {short_url}, doc: {has_doc})"),
            );
            last_diag_at = Instant::now();
        }

        thread::sleep(Duration::from_millis(500));
    }

    mgr.update_job(
        &job_id,
        "failed",
        format!("Auto-login timeout ({timeout_secs} detik) sebelum masuk Gmail"),
    );
}
}

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn run_auto_login_worker(
    mgr: Arc<AutoLoginState>,
    job_id: String,
    chrome_exe: PathBuf,
    user_data_override: String,
    directory: String,
    creds: AutoLoginCredentials,
    is_custom_dir: bool,
    extra_launch_args: String,
    options: AutoLoginOptions,
) {
    win_auto_login::run_auto_login_worker(
        mgr,
        job_id,
        chrome_exe,
        user_data_override,
        directory,
        creds,
        is_custom_dir,
        extra_launch_args,
        options,
    );
}

#[cfg(not(windows))]
#[allow(clippy::too_many_arguments)]
fn run_auto_login_worker(
    mgr: Arc<AutoLoginState>,
    job_id: String,
    chrome_exe: PathBuf,
    user_data_override: String,
    directory: String,
    creds: AutoLoginCredentials,
    is_custom_dir: bool,
    extra_launch_args: String,
    options: AutoLoginOptions,
) {
    let continue_target = format!("https://mail.google.com/mail/?cb_login={job_id}");
    let mut login_url = format!(
        "https://accounts.google.com/ServiceLogin?service=mail&passive=true&continue={}",
        percent_encode_query(&continue_target)
    );
    if !creds.email.trim().is_empty() {
        login_url.push_str(&format!("&Email={}", percent_encode_query(creds.email.trim())));
    }

    let base_flags = "--new-window --no-first-run --no-default-browser-check --disable-signin-promo";
    let combined_flags = if extra_launch_args.trim().is_empty() {
        base_flags.to_string()
    } else {
        format!("{base_flags} {}", extra_launch_args.trim())
    };

    let spawn_res = if is_custom_dir {
        spawn_custom_profile(&chrome_exe, &directory, false, &combined_flags, &login_url)
    } else {
        spawn_standard_profile(
            &chrome_exe,
            &user_data_override,
            &directory,
            false,
            &combined_flags,
            &login_url,
        )
    };
    match spawn_res {
        Ok(()) => {
            if options.auto_skip_manual {
                mgr.update_job(
                    &job_id,
                    "needs_manual",
                    "Chrome dibuka — auto-isi UIA khusus Windows, ditandai Perlu Verif QR/Manual",
                );
            } else {
                mgr.update_job(
                    &job_id,
                    "waiting_manual",
                    "Chrome dibuka — auto-isi UIA khusus Windows, silakan selesaikan login manual di Chrome",
                );
            }
        }
        Err(err) => mgr.update_job(&job_id, "failed", err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_profile_account_input() {
        assert_eq!(parse_profile_account_input(""), ParsedAccountInput::Empty);
        assert_eq!(parse_profile_account_input("   "), ParsedAccountInput::Empty);
        assert_eq!(
            parse_profile_account_input("Profile 12"),
            ParsedAccountInput::Empty
        );

        assert_eq!(
            parse_profile_account_input("  user@gmail.com  "),
            ParsedAccountInput::EmailOnly("user@gmail.com".to_string())
        );

        assert_eq!(
            parse_profile_account_input("demo.user@gmail.com|DemoPass123!|JBSWY3DPEHPK3PXP"),
            ParsedAccountInput::AutoLogin(AutoLoginCredentials {
                email: "demo.user@gmail.com".to_string(),
                password: "DemoPass123!".to_string(),
                totp_secret: "JBSWY3DPEHPK3PXP".to_string(),
            })
        );

        assert_eq!(
            parse_profile_account_input("\u{feff}alice@gmail.com|pass123"),
            ParsedAccountInput::AutoLogin(AutoLoginCredentials {
                email: "alice@gmail.com".to_string(),
                password: "pass123".to_string(),
                totp_secret: String::new(),
            })
        );

        assert_eq!(
            parse_profile_account_input("bob|secret|recovery@gmail.com|abcd efgh ijkl mnop"),
            ParsedAccountInput::AutoLogin(AutoLoginCredentials {
                email: "bob@gmail.com".to_string(),
                password: "secret".to_string(),
                totp_secret: "ABCDEFGHIJKLMNOP".to_string(),
            })
        );

        assert_eq!(
            parse_profile_account_input("carol@gmail.com----pw99----rec@yahoo.com----JBSWY3DPEHPK3PXP"),
            ParsedAccountInput::AutoLogin(AutoLoginCredentials {
                email: "carol@gmail.com".to_string(),
                password: "pw99".to_string(),
                totp_secret: "JBSWY3DPEHPK3PXP".to_string(),
            })
        );

        assert_eq!(
            parse_profile_account_input("onlyemail@gmail.com|"),
            ParsedAccountInput::EmailOnly("onlyemail@gmail.com".to_string())
        );

        assert!(looks_like_account_input("a@b.com"));
        assert!(looks_like_account_input("a@b.com|pw|totp"));
        assert!(!looks_like_account_input("Kerja Kantor"));
    }

    #[test]
    fn test_totp_rfc6238_vectors() {
        // RFC 6238 Appendix B test key: ASCII "12345678901234567890" -> Base32 "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"
        let secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        // Official 8-digit vectors truncated mod 1_000_000 for 6-digit TOTP:
        // t=59: 94287082 -> 287082
        assert_eq!(generate_totp_at(secret, 59), Some(("287082".to_string(), 1)));
        // t=1111111109: 07081804 -> 081804 (1111111109 % 30 == 29 -> remaining == 1)
        assert_eq!(
            generate_totp_at(secret, 1_111_111_109),
            Some(("081804".to_string(), 1))
        );
        // t=1234567890: 89005924 -> 005924
        assert_eq!(
            generate_totp_at(secret, 1_234_567_890),
            Some(("005924".to_string(), 30))
        );
    }

    #[test]
    fn test_totp_matches_sample_secret() {
        let (code, rem) = generate_totp_at("jbsw y3dp-ehpk 3pxp", 1_765_000_000)
            .expect("valid base32 secret");
        assert_eq!(code, "934016");
        assert_eq!(rem, 20);
    }

    #[test]
    fn test_parse_totp_input_variants() {
        let raw = parse_totp_input("jbsw y3dp-ehpk 3pxp").expect("raw base32");
        assert_eq!(raw.secret, "JBSWY3DPEHPK3PXP");
        assert!(raw.suggested_name.is_empty());
        assert!(raw.suggested_issuer.is_empty());

        let uri = parse_totp_input(
            "otpauth://totp/Google:alice%40gmail.com?secret=JBSWY3DPEHPK3PXP&issuer=Google",
        )
        .expect("otpauth uri");
        assert_eq!(uri.secret, "JBSWY3DPEHPK3PXP");
        assert_eq!(uri.suggested_name, "alice@gmail.com");
        assert_eq!(uri.suggested_issuer, "Google");

        let uri_encoded_colon = parse_totp_input(
            "otpauth://totp/GitHub%3Adev%20ops?secret=jbsw%20y3dpehpk3pxp&issuer=GitHub",
        )
        .expect("otpauth encoded colon");
        assert_eq!(uri_encoded_colon.secret, "JBSWY3DPEHPK3PXP");
        assert_eq!(uri_encoded_colon.suggested_name, "dev ops");
        assert_eq!(uri_encoded_colon.suggested_issuer, "GitHub");

        let pipe = parse_totp_input("bob@gmail.com|Pass123|JBSWY3DPEHPK3PXP").expect("pipe input");
        assert_eq!(pipe.secret, "JBSWY3DPEHPK3PXP");
        assert_eq!(pipe.suggested_name, "bob@gmail.com");
        assert!(pipe.suggested_issuer.is_empty());

        assert!(parse_totp_input("").is_err());
        assert!(parse_totp_input("ABCD").is_err());
        assert!(parse_totp_input("1890").is_err());
        assert!(parse_totp_input("bob@gmail.com|Pass123").is_err());
    }

    #[test]
    fn test_classify_google_challenge_screens() {
        // Phone number entry screen on /challenge/ipp (with "Standard message and data rates may apply.")
        let phone_ipp_text = "verify it's you there is something unusual about your activity. enter a phone number to get a text message with a verification code. phone number google will store this number and only use it for security purposes. standard message and data rates may apply. try another way next";
        assert_eq!(
            classify_google_challenge(
                "https://accounts.google.com/v3/signin/challenge/ipp?tl=abc",
                phone_ipp_text
            ),
            GoogleChallengeKind::PhoneEntry
        );

        // Phone number entry screen on /challenge/iap
        assert_eq!(
            classify_google_challenge(
                "https://accounts.google.com/signin/v2/challenge/iap",
                "verify it's you enter a phone number to get a text message with a verification code."
            ),
            GoogleChallengeKind::PhoneEntry
        );

        // Phone number entry screen in Indonesian
        assert_eq!(
            classify_google_challenge(
                "https://accounts.google.com/v3/signin/challenge/ipp",
                "masukkan nomor telepon untuk mendapatkan pesan teks berisi kode verifikasi."
            ),
            GoogleChallengeKind::PhoneEntry
        );

        // Sent SMS code screen on /challenge/ipp
        let sms_sent_text = "verify it's you a text message with a 6-digit verification code was just sent to 0852-2017-6614. enter code g- try another way next";
        assert_eq!(
            classify_google_challenge(
                "https://accounts.google.com/v3/signin/challenge/ipp?tl=abc",
                sms_sent_text
            ),
            GoogleChallengeKind::SmsCode
        );

        // Sent SMS code screen in Indonesian
        assert_eq!(
            classify_google_challenge(
                "https://accounts.google.com/v3/signin/challenge/ipp?tl=abc",
                "pesan teks berisi kode verifikasi 6 digit baru saja dikirim ke 0852-2017-6614. masukkan kode"
            ),
            GoogleChallengeKind::SmsCode
        );

        // TOTP Authenticator screen on /challenge/totp
        assert_eq!(
            classify_google_challenge(
                "https://accounts.google.com/v3/signin/challenge/totp?tl=abc",
                "verify it's you get a verification code from the google authenticator app enter code next"
            ),
            GoogleChallengeKind::Totp
        );

        // Password screen should be Other (handled separately)
        assert_eq!(
            classify_google_challenge(
                "https://accounts.google.com/v3/signin/challenge/pwd?tl=abc",
                "welcome enter your password next"
            ),
            GoogleChallengeKind::Other
        );

        // Truncated page where only input accessible name ("phone number") or phrase survived
        assert_eq!(
            classify_google_challenge(
                "https://accounts.google.com/signin/v2/challenge/iap",
                "phone number"
            ),
            GoogleChallengeKind::PhoneEntry
        );
        assert_eq!(
            classify_google_challenge(
                "https://accounts.google.com/v3/signin/challenge/ipp?tl=abc",
                "get a text message with a verification code"
            ),
            GoogleChallengeKind::PhoneEntry
        );

        // QR verify screen mentions "phone number" — must classify as QrVerify, NOT PhoneEntry
        let qr_text = "verify your info to continue google needs to verify some info about your device or phone number before you can continue. this helps keep you and others safe online by preventing abuse from computer programs or bots. scan the qr code with your phone open your camera app, scan the code, and tap the link. or, type g.co/verify/j7xnjpxv into your mobile device's browser. try another way";
        assert_eq!(
            classify_google_challenge(
                "https://accounts.google.com/signin/v2/challenge/iap",
                qr_text
            ),
            GoogleChallengeKind::QrVerify
        );
        assert_eq!(
            classify_google_challenge(
                "https://accounts.google.com/v3/signin/idv",
                qr_text
            ),
            GoogleChallengeKind::QrVerify
        );
    }

    #[test]
    fn test_values_match_after_fill() {
        assert!(values_match_after_fill("123456", "123456"));
        assert!(values_match_after_fill("+6281234567890", "+62 812-3456-7890"));
        assert!(values_match_after_fill("+6281234567890", "0812-3456-7890"));
        assert!(values_match_after_fill("+6281234567890", "812-3456-7890"));
        assert!(!values_match_after_fill("+6281234567890", ""));
        assert!(!values_match_after_fill("+6281234567890", "+62 899-9999-9999"));
    }

    #[test]
    fn test_should_click_try_another_way_guards() {
        // Never click via PRIORITY 3 on QrVerify (handled by dedicated qr_try_another_attempts block)
        assert!(!should_click_try_another_way(
            true,
            0,
            "https://accounts.google.com/signin/v2/challenge/iap",
            "verify your info to continue scan the qr code with your phone",
            GoogleChallengeKind::QrVerify,
            true,
            false,
        ));
        // Never click on PhoneEntry (whether OTPCepat is enabled or not)
        assert!(!should_click_try_another_way(
            true,
            0,
            "https://accounts.google.com/v3/signin/challenge/ipp?tl=abc",
            "enter a phone number to get a text message with a verification code.",
            GoogleChallengeKind::PhoneEntry,
            true,
            false,
        ));
        assert!(!should_click_try_another_way(
            true,
            0,
            "https://accounts.google.com/v3/signin/challenge/ipp?tl=abc",
            "enter a phone number to get a text message with a verification code.",
            GoogleChallengeKind::PhoneEntry,
            false,
            false,
        ));

        // Never click while page text is empty (UIA/DOM still transitioning)
        assert!(!should_click_try_another_way(
            true,
            0,
            "https://accounts.google.com/v3/signin/challenge/ipp?tl=abc",
            "   ",
            GoogleChallengeKind::Other,
            false,
            false,
        ));

        // Never click on /challenge/iap or /challenge/ipp when OTPCepat is ready
        assert!(!should_click_try_another_way(
            true,
            0,
            "https://accounts.google.com/v3/signin/challenge/iap?tl=abc",
            "verify it's you",
            GoogleChallengeKind::Other,
            true,
            false,
        ));
        assert!(!should_click_try_another_way(
            true,
            0,
            "https://accounts.google.com/v3/signin/challenge/ipp?tl=abc",
            "verify it's you",
            GoogleChallengeKind::Other,
            true,
            false,
        ));

        // Never click while an OTPCepat order is active
        assert!(!should_click_try_another_way(
            true,
            0,
            "https://accounts.google.com/v3/signin/challenge/dp?tl=abc",
            "tap yes on your phone",
            GoogleChallengeKind::Other,
            true,
            true,
        ));

        // Allow on Google Prompt when user has TOTP secret and no active OTP order
        assert!(should_click_try_another_way(
            true,
            0,
            "https://accounts.google.com/v3/signin/challenge/dp?tl=abc",
            "tap yes on your phone",
            GoogleChallengeKind::Other,
            false,
            false,
        ));

        // Never click on /challenge/totp, /challenge/selection, or /challenge/pwd
        for url in [
            "https://accounts.google.com/v3/signin/challenge/totp?tl=abc",
            "https://accounts.google.com/v3/signin/challenge/selection?tl=abc",
            "https://accounts.google.com/v3/signin/challenge/pwd?tl=abc",
        ] {
            assert!(!should_click_try_another_way(
                true,
                0,
                url,
                "verify it's you",
                GoogleChallengeKind::Other,
                false,
                false,
            ));
        }
    }

    #[test]
    fn test_should_skip_speedbump() {
        assert!(!should_skip_speedbump(
            "https://accounts.google.com/signin/v2/speedbump/idvchallenge?tl=abc",
            "verify it's you",
            false,
        ));
        assert!(!should_skip_speedbump(
            "https://accounts.google.com/signin/v2/speedbump/anything?tl=abc",
            "verify it's you",
            true,
        ));
        assert!(!should_skip_speedbump(
            "https://accounts.google.com/signin/v2/speedbump/anything?tl=abc",
            "enter a phone number to get a text message",
            false,
        ));
        assert!(should_skip_speedbump(
            "https://gds.google.com/web/homeaddress",
            "home address",
            false,
        ));
        assert!(should_skip_speedbump(
            "https://accounts.google.com/signin/v2/speedbump/gaplustos",
            "set a home address",
            false,
        ));
    }

    #[test]
    fn test_classify_sms_idv_and_totp_indonesian() {
        assert_eq!(
            classify_google_challenge(
                "https://accounts.google.com/signin/v2/speedbump/idvchallenge?tl=abc",
                "verify your identity enter code g- next"
            ),
            GoogleChallengeKind::SmsCode
        );
        assert_eq!(
            classify_google_challenge(
                "https://accounts.google.com/signin/v2/challenge/iap",
                "kode verifikasi telah dikirim ke +628123456789 gunakan nomor telepon lain"
            ),
            GoogleChallengeKind::SmsCode
        );
        assert_eq!(
            classify_google_challenge(
                "https://accounts.google.com/v3/signin/challenge/totp",
                "verifikasi 2 langkah aplikasi authenticator masukkan kode"
            ),
            GoogleChallengeKind::Totp
        );
    }

    #[test]
    fn test_resolve_challenge_and_active_otp_polling() {
        assert_eq!(
            resolve_google_challenge_kind(
                "https://accounts.google.com/signin/v2/speedbump/idvchallenge",
                "verify your identity",
                false,
                true,
            ),
            GoogleChallengeKind::SmsCode
        );

        assert!(should_poll_active_otp(
            false,
            GoogleChallengeKind::Other,
            false,
            "https://accounts.google.com/signin/v2/speedbump/idvchallenge",
            "verify your identity",
        ));
        assert!(should_poll_active_otp(
            false,
            GoogleChallengeKind::SmsCode,
            true,
            "https://accounts.google.com/v3/signin/challenge/ipp",
            "enter code",
        ));
        assert!(!should_poll_active_otp(
            false,
            GoogleChallengeKind::PhoneEntry,
            false,
            "https://accounts.google.com/v3/signin/challenge/ipp",
            "enter a phone number",
        ));
        assert!(!should_poll_active_otp(
            false,
            GoogleChallengeKind::QrVerify,
            false,
            "https://accounts.google.com/v3/signin/idv",
            "scan the qr code",
        ));
        assert!(!should_poll_active_otp(
            false,
            GoogleChallengeKind::Totp,
            false,
            "https://accounts.google.com/v3/signin/challenge/totp",
            "google authenticator",
        ));
        assert!(!should_poll_active_otp(
            true,
            GoogleChallengeKind::SmsCode,
            true,
            "https://accounts.google.com/v3/signin/challenge/ipp",
            "enter code",
        ));
        assert!(!should_poll_active_otp(
            false,
            GoogleChallengeKind::Other,
            false,
            "https://accounts.google.com/v3/signin/rejected",
            "couldn't sign you in",
        ));
        assert!(!should_poll_active_otp(
            false,
            GoogleChallengeKind::Other,
            false,
            "https://accounts.google.com/v3/signin/challenge/ipp",
            "couldn't sign you in",
        ));
    }

    #[test]
    fn test_is_otpcepat_order_terminated() {
        assert!(is_otpcepat_order_terminated("Canceled"));
        assert!(is_otpcepat_order_terminated("cancelled"));
        assert!(is_otpcepat_order_terminated("Expired"));
        assert!(is_otpcepat_order_terminated("Refunded"));
        assert!(is_otpcepat_order_terminated("Dibatalkan"));
        assert!(is_otpcepat_order_terminated("Failed"));
        assert!(!is_otpcepat_order_terminated("Waiting SMS"));
        assert!(!is_otpcepat_order_terminated("Recieved"));
    }

    #[test]
    fn test_should_enter_manual_phone_handoff() {
        // Never when OTPCepat is enabled
        assert!(!should_enter_manual_phone_handoff(
            true,
            GoogleChallengeKind::PhoneEntry,
            true,
            false,
            true,
            1,
        ));
        assert!(!should_enter_manual_phone_handoff(
            true,
            GoogleChallengeKind::SmsCode,
            false,
            true,
            false,
            0,
        ));

        // Phone entry / phoneNumberId with OTPCepat off -> always handoff to manual
        assert!(should_enter_manual_phone_handoff(
            false,
            GoogleChallengeKind::PhoneEntry,
            false,
            false,
            true,
            1,
        ));
        assert!(should_enter_manual_phone_handoff(
            false,
            GoogleChallengeKind::Other,
            true,
            false,
            false,
            0,
        ));

        // SMS code with OTPCepat off -> handoff if no TOTP or TOTP already attempted
        assert!(should_enter_manual_phone_handoff(
            false,
            GoogleChallengeKind::SmsCode,
            false,
            true,
            true,
            1,
        ));
        assert!(should_enter_manual_phone_handoff(
            false,
            GoogleChallengeKind::SmsCode,
            false,
            false,
            false,
            0,
        ));
        // Bound SMS before TOTP was tried -> allow switching to TOTP first
        assert!(!should_enter_manual_phone_handoff(
            false,
            GoogleChallengeKind::SmsCode,
            false,
            true,
            true,
            0,
        ));

        // QrVerify should still click 'Try another way' to reach PhoneEntry
        assert!(!should_enter_manual_phone_handoff(
            false,
            GoogleChallengeKind::QrVerify,
            false,
            false,
            false,
            0,
        ));
    }
}
