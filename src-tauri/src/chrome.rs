use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
#[cfg(windows)]
use std::os::windows::fs::MetadataExt;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};
#[cfg(windows)]
use windows::core::{BOOL, GUID};
#[cfg(windows)]
use windows::Win32::Foundation::{HWND, LPARAM, PROPERTYKEY, RPC_E_CHANGED_MODE, S_FALSE, S_OK};
#[cfg(windows)]
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PROPVARIANT};
#[cfg(windows)]
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
#[cfg(windows)]
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
#[cfg(windows)]
use windows::Win32::System::Variant::{VT_BSTR, VT_LPWSTR};
#[cfg(windows)]
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, EnumWindows, GetClassNameW, GetForegroundWindow,
    GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible,
    SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
const CHROMEBOX_PROXY_BYPASS_LIST: &str = "localhost;127.0.0.1;<local>";

const MAX_AVATAR_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleAccountInfo {
    pub email: String,
    pub name: String,
    pub gaia_id: String,
    pub hosted_domain: String,
    pub is_primary: bool,
    pub session_index: Option<u32>,
    /// "logged_in" | "paused" | "logged_out"
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RawChromeProfile {
    pub directory: String,
    pub name: String,
    pub gaia_name: String,
    pub email: String,
    pub hosted_domain: String,
    pub is_managed: bool,
    pub is_ephemeral: bool,
    pub active_time: f64,
    pub accent_color: String,
    pub avatar_file: String,
    pub has_avatar: bool,
    /// "logged_in" | "paused" | "logged_out"
    pub auth_status: String,
    pub signin_pending: bool,
    pub sync_paused: bool,
    pub ai_subscription_tier: i64,
    /// e.g. "AI Pro", "AI Ultra", "AI Plus", "Workspace", "Free", ""
    pub detected_plan: String,
    pub accounts: Vec<GoogleAccountInfo>,
}

#[derive(Debug, Default)]
struct CookieListedAccount {
    display_name: String,
    email: String,
    gaia_id: String,
    is_default: bool,
    session_index: Option<u32>,
    valid_session: bool,
    signed_out: bool,
}

#[derive(Debug, Default)]
struct PrefAccountEntry {
    email: String,
    full_name: String,
    gaia_id: String,
    hosted_domain: String,
}

#[derive(Debug, Default)]
struct ProfilePrefDetails {
    signin_pending: bool,
    sync_paused: bool,
    cached_auth_error: bool,
    pref_ai_tier: Option<i64>,
    pref_has_subscription_benefits: bool,
    pref_accounts: Vec<PrefAccountEntry>,
    cookie_accounts: Vec<CookieListedAccount>,
}

pub fn resolve_chrome_exe(override_path: &str) -> Result<PathBuf, String> {
    let trimmed = override_path.trim();
    if !trimmed.is_empty() {
        let p = PathBuf::from(trimmed);
        if p.is_file() {
            return Ok(p);
        }
        return Err(format!("Path executable Chrome custom tidak ditemukan: {trimmed}"));
    }

    #[cfg(windows)]
    {
        let mut candidates = vec![
            PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
            PathBuf::from(r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe"),
        ];
        if let Ok(local_app_data) = env::var("LOCALAPPDATA") {
            candidates
                .push(PathBuf::from(local_app_data).join(r"Google\Chrome\Application\chrome.exe"));
        }

        return candidates
            .into_iter()
            .find(|p| p.is_file())
            .ok_or_else(|| {
                "chrome.exe tidak ditemukan di lokasi standar. Atur path manual di Pengaturan."
                    .to_string()
            });
    }

    #[cfg(not(windows))]
    {
        let mut candidates = vec![
            PathBuf::from("/usr/bin/google-chrome-stable"),
            PathBuf::from("/usr/bin/google-chrome"),
            PathBuf::from("/usr/bin/chromium"),
            PathBuf::from("/usr/bin/chromium-browser"),
            PathBuf::from("/snap/bin/chromium"),
            PathBuf::from("/var/lib/flatpak/exports/bin/com.google.Chrome"),
        ];
        if let Ok(path_var) = env::var("PATH") {
            for dir in env::split_paths(&path_var) {
                for bin in [
                    "google-chrome-stable",
                    "google-chrome",
                    "chromium",
                    "chromium-browser",
                ] {
                    candidates.push(dir.join(bin));
                }
            }
        }

        candidates
            .into_iter()
            .find(|p| p.is_file())
            .ok_or_else(|| {
                "Google Chrome / Chromium tidak ditemukan di Linux. Atur path binary manual di Pengaturan."
                    .to_string()
            })
    }
}

pub fn resolve_user_data_dir(override_path: &str) -> Result<PathBuf, String> {
    let trimmed = override_path.trim();
    if !trimmed.is_empty() {
        let p = PathBuf::from(trimmed);
        if p.is_dir() {
            return Ok(p);
        }
        return Err(format!("Folder User Data custom tidak ditemukan: {trimmed}"));
    }

    #[cfg(windows)]
    {
        let local_app_data = env::var("LOCALAPPDATA")
            .map_err(|_| "Variabel lingkungan LOCALAPPDATA tidak tersedia".to_string())?;
        let default_dir = PathBuf::from(local_app_data).join(r"Google\Chrome\User Data");
        return if default_dir.is_dir() {
            Ok(default_dir)
        } else {
            Err(format!(
                "Folder User Data Chrome tidak ditemukan di {}",
                default_dir.display()
            ))
        };
    }

    #[cfg(not(windows))]
    {
        let mut candidates = Vec::new();
        if let Ok(xdg) = env::var("XDG_CONFIG_HOME") {
            let x = xdg.trim();
            if !x.is_empty() {
                candidates.push(PathBuf::from(x).join("google-chrome"));
                candidates.push(PathBuf::from(x).join("chromium"));
            }
        }
        if let Ok(home) = env::var("HOME") {
            let h = PathBuf::from(home);
            candidates.push(h.join(".config/google-chrome"));
            candidates.push(h.join(".config/chromium"));
            candidates.push(h.join("snap/chromium/common/chromium"));
        }

        candidates
            .into_iter()
            .find(|p| p.is_dir())
            .ok_or_else(|| {
                "Folder User Data Chrome/Chromium tidak ditemukan (mis. ~/.config/google-chrome). Atur manual di Pengaturan."
                    .to_string()
            })
    }
}

fn argb_to_hex(val: Option<&Value>) -> Option<String> {
    let n = val?.as_i64()?;
    let argb = n as u32;
    let r = (argb >> 16) & 0xFF;
    let g = (argb >> 8) & 0xFF;
    let b = argb & 0xFF;
    // Skip near-black Chrome dark-theme colors so card accents stay visible
    if r + g + b < 96 {
        return None;
    }
    Some(format!("#{r:02X}{g:02X}{b:02X}"))
}

fn fallback_accent_color(seed: &str) -> String {
    const PALETTE: [&str; 10] = [
        "#3B82F6", "#10B981", "#F59E0B", "#EF4444", "#8B5CF6",
        "#06B6D4", "#EC4899", "#14B8A6", "#6366F1", "#F97316",
    ];
    let hash = seed
        .bytes()
        .fold(0usize, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize));
    PALETTE[hash % PALETTE.len()].to_string()
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut val = 0u64;
    let mut shift = 0u32;
    while *pos < buf.len() && shift < 64 {
        let b = buf[*pos];
        *pos += 1;
        val |= ((b & 0x7F) as u64) << shift;
        if b & 0x80 == 0 {
            return Some(val);
        }
        shift += 7;
    }
    None
}

fn skip_wire_value(buf: &[u8], pos: &mut usize, wire_type: u64) -> bool {
    match wire_type {
        0 => read_varint(buf, pos).is_some(),
        1 => {
            if *pos + 8 <= buf.len() {
                *pos += 8;
                true
            } else {
                false
            }
        }
        2 => {
            let Some(len) = read_varint(buf, pos) else {
                return false;
            };
            let len = len as usize;
            if *pos + len <= buf.len() {
                *pos += len;
                true
            } else {
                false
            }
        }
        5 => {
            if *pos + 4 <= buf.len() {
                *pos += 4;
                true
            } else {
                false
            }
        }
        _ => false,
    }
}

fn parse_single_cookie_account(buf: &[u8]) -> Option<CookieListedAccount> {
    let mut acc = CookieListedAccount::default();
    let mut pos = 0usize;

    while pos < buf.len() {
        let tag = read_varint(buf, &mut pos)?;
        let field = tag >> 3;
        let wire = tag & 0x07;

        match (field, wire) {
            (2, 2) => {
                let len = read_varint(buf, &mut pos)? as usize;
                let end = pos.checked_add(len)?;
                if end > buf.len() {
                    return None;
                }
                acc.display_name = String::from_utf8_lossy(&buf[pos..end]).trim().to_string();
                pos = end;
            }
            (3, 2) => {
                let len = read_varint(buf, &mut pos)? as usize;
                let end = pos.checked_add(len)?;
                if end > buf.len() {
                    return None;
                }
                acc.email = String::from_utf8_lossy(&buf[pos..end]).trim().to_string();
                pos = end;
            }
            (5, 0) => {
                acc.is_default = read_varint(buf, &mut pos)? != 0;
            }
            (7, 0) => {
                acc.session_index = Some(read_varint(buf, &mut pos)? as u32);
            }
            (9, 0) => {
                acc.valid_session = read_varint(buf, &mut pos)? != 0;
            }
            (10, 2) => {
                let len = read_varint(buf, &mut pos)? as usize;
                let end = pos.checked_add(len)?;
                if end > buf.len() {
                    return None;
                }
                acc.gaia_id = String::from_utf8_lossy(&buf[pos..end]).trim().to_string();
                pos = end;
            }
            (14, 0) => {
                acc.signed_out = read_varint(buf, &mut pos)? != 0;
            }
            _ => {
                if !skip_wire_value(buf, &mut pos, wire) {
                    return None;
                }
            }
        }
    }

    if acc.email.is_empty() && acc.gaia_id.is_empty() {
        None
    } else {
        Some(acc)
    }
}

fn decode_list_accounts_proto(b64: &str) -> Vec<CookieListedAccount> {
    let Ok(bytes) = STANDARD.decode(b64.trim()) else {
        return Vec::new();
    };
    let mut accounts = Vec::new();
    let mut pos = 0usize;

    while pos < bytes.len() {
        let Some(tag) = read_varint(&bytes, &mut pos) else {
            break;
        };
        let field = tag >> 3;
        let wire = tag & 0x07;

        if field == 1 && wire == 2 {
            let Some(len) = read_varint(&bytes, &mut pos) else {
                break;
            };
            let len = len as usize;
            let Some(end) = pos.checked_add(len) else {
                break;
            };
            if end > bytes.len() {
                break;
            }
            if let Some(acc) = parse_single_cookie_account(&bytes[pos..end]) {
                accounts.push(acc);
            }
            pos = end;
        } else if !skip_wire_value(&bytes, &mut pos, wire) {
            break;
        }
    }
    accounts
}

fn is_nonzero_timestamp_val(val: Option<&Value>) -> bool {
    match val {
        Some(Value::String(s)) => {
            let t = s.trim();
            !t.is_empty() && t != "0"
        }
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        _ => false,
    }
}

fn extract_plan_hints(json: &Value) -> (Option<i64>, bool) {
    let ai_tier = json
        .pointer("/account_values/sync/ai_subscription_tier")
        .or_else(|| json.pointer("/sync/ai_subscription_tier"))
        .and_then(Value::as_i64);
    let has_benefits = json
        .pointer("/account_values/sync/subscription_benefits")
        .or_else(|| json.pointer("/sync/subscription_benefits"))
        .and_then(Value::as_array)
        .map(|arr| !arr.is_empty())
        .unwrap_or(false);
    (ai_tier, has_benefits)
}

fn read_profile_preferences(profile_dir: &Path) -> ProfilePrefDetails {
    let mut out = ProfilePrefDetails::default();
    let pref_path = profile_dir.join("Preferences");
    if let Ok(raw) = fs::read_to_string(&pref_path) {
        if let Ok(json) = serde_json::from_str::<Value>(&raw) {
            out.signin_pending =
                is_nonzero_timestamp_val(json.pointer("/signin/signin_pending_start_time"));
            out.sync_paused =
                is_nonzero_timestamp_val(json.pointer("/signin/sync_paused_start_time"));
            out.cached_auth_error = json
                .pointer("/sync/cached_persistent_auth_error")
                .and_then(Value::as_bool)
                .unwrap_or(false);

            let (ai_tier, has_benefits) = extract_plan_hints(&json);
            out.pref_ai_tier = ai_tier;
            out.pref_has_subscription_benefits = has_benefits;

            if let Some(arr) = json.get("account_info").and_then(Value::as_array) {
                for item in arr {
                    let email = item
                        .get("email")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let gaia_id = item
                        .get("gaia")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    if email.is_empty() && gaia_id.is_empty() {
                        continue;
                    }
                    let full_name = item
                        .get("full_name")
                        .and_then(Value::as_str)
                        .or_else(|| item.get("given_name").and_then(Value::as_str))
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let hosted_domain = item
                        .get("hd")
                        .and_then(Value::as_str)
                        .filter(|s| *s != "NO_HOSTED_DOMAIN")
                        .unwrap_or("")
                        .trim()
                        .to_string();

                    out.pref_accounts.push(PrefAccountEntry {
                        email,
                        full_name,
                        gaia_id,
                        hosted_domain,
                    });
                }
            }

            if let Some(b64) = json
                .pointer("/gaia_cookie/last_list_accounts_binary_data")
                .and_then(Value::as_str)
            {
                out.cookie_accounts = decode_list_accounts_proto(b64);
            }
        }
    }

    if out.pref_ai_tier.unwrap_or(0) <= 0 || !out.pref_has_subscription_benefits {
        let secure_pref_path = profile_dir.join("Secure Preferences");
        if let Ok(raw) = fs::read_to_string(&secure_pref_path) {
            if let Ok(json) = serde_json::from_str::<Value>(&raw) {
                let (sec_tier, sec_benefits) = extract_plan_hints(&json);
                if out.pref_ai_tier.unwrap_or(0) <= 0 {
                    if let Some(t) = sec_tier.filter(|&v| v > 0) {
                        out.pref_ai_tier = Some(t);
                    }
                }
                if sec_benefits {
                    out.pref_has_subscription_benefits = true;
                }
            }
        }
    }

    out
}

#[allow(dead_code)]
pub fn map_ai_tier_to_plan(tier: i64, is_managed: bool, hosted_domain: &str, has_account: bool) -> String {
    map_ai_tier_and_benefits_to_plan(tier, false, is_managed, hosted_domain, has_account)
}

pub fn map_ai_tier_and_benefits_to_plan(
    tier: i64,
    has_subscription_benefits: bool,
    is_managed: bool,
    hosted_domain: &str,
    has_account: bool,
) -> String {
    match tier {
        1 => "AI Pro".to_string(),
        2 => "AI Ultra".to_string(),
        3 => "AI Plus".to_string(),
        t if t > 3 => format!("AI Plan (Tier {t})"),
        _ => {
            if has_subscription_benefits {
                "Google One".to_string()
            } else if is_managed || !hosted_domain.trim().is_empty() {
                "Workspace".to_string()
            } else if has_account {
                "Free".to_string()
            } else {
                String::new()
            }
        }
    }
}

fn build_accounts_and_auth_status(
    primary_gaia_id: &str,
    primary_email: &str,
    primary_name: &str,
    primary_hd: &str,
    prefs: &ProfilePrefDetails,
) -> (Vec<GoogleAccountInfo>, String) {
    let mut by_key: HashMap<String, GoogleAccountInfo> = HashMap::new();
    let mut order: Vec<String> = Vec::new();

    let norm_key = |email: &str, gaia: &str| -> String {
        if !email.trim().is_empty() {
            email.trim().to_lowercase()
        } else {
            format!("gaia:{}", gaia.trim())
        }
    };

    let primary_email_lc = primary_email.trim().to_lowercase();
    let primary_gaia_clean = primary_gaia_id.trim();

    let is_primary_match = |email: &str, gaia: &str, is_default: bool| -> bool {
        (!primary_email_lc.is_empty() && email.trim().to_lowercase() == primary_email_lc)
            || (!primary_gaia_clean.is_empty() && gaia.trim() == primary_gaia_clean)
            || (primary_email_lc.is_empty() && primary_gaia_clean.is_empty() && is_default)
    };

    // 1. Seed from gaia_cookie protobuf (most accurate for multi-account & web login/logout status)
    for ca in &prefs.cookie_accounts {
        let key = norm_key(&ca.email, &ca.gaia_id);
        let status = if ca.signed_out {
            "logged_out"
        } else if ca.valid_session {
            "logged_in"
        } else {
            "paused"
        };
        let is_primary = is_primary_match(&ca.email, &ca.gaia_id, ca.is_default);
        let entry = GoogleAccountInfo {
            email: ca.email.clone(),
            name: ca.display_name.clone(),
            gaia_id: ca.gaia_id.clone(),
            hosted_domain: String::new(),
            is_primary,
            session_index: ca.session_index,
            status: status.to_string(),
        };
        if !by_key.contains_key(&key) {
            order.push(key.clone());
        }
        by_key.insert(key, entry);
    }

    // 2. Enrich / add from Preferences account_info
    for pa in &prefs.pref_accounts {
        let key = norm_key(&pa.email, &pa.gaia_id);
        let is_primary = is_primary_match(&pa.email, &pa.gaia_id, false);
        if let Some(existing) = by_key.get_mut(&key) {
            if existing.name.is_empty() && !pa.full_name.is_empty() {
                existing.name = pa.full_name.clone();
            }
            if existing.hosted_domain.is_empty() && !pa.hosted_domain.is_empty() {
                existing.hosted_domain = pa.hosted_domain.clone();
            }
            if existing.gaia_id.is_empty() && !pa.gaia_id.is_empty() {
                existing.gaia_id = pa.gaia_id.clone();
            }
            if is_primary {
                existing.is_primary = true;
            }
        } else {
            let status = if prefs.signin_pending || prefs.cached_auth_error {
                "paused"
            } else if !primary_gaia_clean.is_empty() || !primary_email_lc.is_empty() {
                "logged_in"
            } else {
                "paused"
            };
            order.push(key.clone());
            by_key.insert(
                key,
                GoogleAccountInfo {
                    email: pa.email.clone(),
                    name: pa.full_name.clone(),
                    gaia_id: pa.gaia_id.clone(),
                    hosted_domain: pa.hosted_domain.clone(),
                    is_primary,
                    session_index: None,
                    status: status.to_string(),
                },
            );
        }
    }

    // 3. Ensure primary Local State account is present if still missing
    if !primary_email_lc.is_empty() || !primary_gaia_clean.is_empty() {
        let key = norm_key(primary_email, primary_gaia_clean);
        if let Some(existing) = by_key.get_mut(&key) {
            existing.is_primary = true;
            if existing.hosted_domain.is_empty() && !primary_hd.is_empty() {
                existing.hosted_domain = primary_hd.to_string();
            }
            if existing.name.is_empty() && !primary_name.is_empty() {
                existing.name = primary_name.to_string();
            }
        } else {
            let status = if prefs.signin_pending || prefs.cached_auth_error {
                "paused"
            } else {
                "logged_in"
            };
            order.insert(0, key.clone());
            by_key.insert(
                key,
                GoogleAccountInfo {
                    email: primary_email.trim().to_string(),
                    name: primary_name.trim().to_string(),
                    gaia_id: primary_gaia_clean.to_string(),
                    hosted_domain: primary_hd.to_string(),
                    is_primary: true,
                    session_index: None,
                    status: status.to_string(),
                },
            );
        }
    }

    let mut accounts: Vec<GoogleAccountInfo> = order
        .into_iter()
        .filter_map(|k| by_key.remove(&k))
        .collect();

    // Sort: primary first, then active logged_in, then session_index, then email
    let rank_status = |s: &str| match s {
        "logged_in" => 0u8,
        "paused" => 1u8,
        _ => 2u8,
    };
    accounts.sort_by(|a, b| {
        b.is_primary
            .cmp(&a.is_primary)
            .then_with(|| rank_status(&a.status).cmp(&rank_status(&b.status)))
            .then_with(|| a.session_index.unwrap_or(999).cmp(&b.session_index.unwrap_or(999)))
            .then_with(|| a.email.to_lowercase().cmp(&b.email.to_lowercase()))
    });

    let any_logged_in = accounts.iter().any(|a| a.status == "logged_in");
    let any_paused = accounts.iter().any(|a| a.status == "paused");
    let primary_broken = prefs.signin_pending || prefs.cached_auth_error;

    let auth_status = if any_logged_in {
        if primary_broken && accounts.iter().find(|a| a.is_primary).map(|a| a.status != "logged_in").unwrap_or(false) {
            "paused"
        } else {
            "logged_in"
        }
    } else if any_paused || (primary_broken && !accounts.is_empty()) {
        "paused"
    } else {
        "logged_out"
    };

    (accounts, auth_status.to_string())
}

pub fn read_chrome_profiles(user_data_dir: &Path) -> Result<Vec<RawChromeProfile>, String> {
    let local_state_path = user_data_dir.join("Local State");
    let raw = fs::read_to_string(&local_state_path).map_err(|e| {
        format!(
            "Gagal membaca {}: {e}",
            local_state_path.display()
        )
    })?;
    let json: Value = serde_json::from_str(&raw)
        .map_err(|e| format!("Format JSON Local State tidak valid: {e}"))?;

    let cache = json
        .pointer("/profile/info_cache")
        .and_then(Value::as_object)
        .ok_or_else(|| "Key profile.info_cache tidak ditemukan di Local State".to_string())?;

    let mut profiles = Vec::with_capacity(cache.len());

    for (dir, info) in cache {
        let is_ephemeral = info
            .get("is_ephemeral")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if is_ephemeral {
            continue;
        }

        let profile_path = user_data_dir.join(dir);
        if !profile_path.is_dir() {
            continue;
        }

        let name = info
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                info.get("shortcut_name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or(dir)
            .to_string();

        let gaia_id = info
            .get("gaia_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();

        let gaia_name = info
            .get("gaia_name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let email = info
            .get("user_name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let hosted_domain = info
            .get("hosted_domain")
            .and_then(Value::as_str)
            .filter(|s| *s != "NO_HOSTED_DOMAIN")
            .unwrap_or("")
            .to_string();

        let is_managed = info
            .get("is_managed")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || !hosted_domain.is_empty();

        let active_time = info
            .get("active_time")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);

        let accent_color = argb_to_hex(info.get("profile_highlight_color"))
            .or_else(|| argb_to_hex(info.get("default_avatar_fill_color")))
            .unwrap_or_else(|| fallback_accent_color(dir));

        let avatar_file = info
            .get("gaia_picture_file_name")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Google Profile Picture.png")
            .to_string();

        let avatar_path = profile_path.join(&avatar_file);
        let fallback_path = profile_path.join("Google Profile Picture.png");
        let resolved_avatar_file = if avatar_path.is_file() {
            avatar_file
        } else if fallback_path.is_file() {
            "Google Profile Picture.png".to_string()
        } else {
            String::new()
        };
        let has_avatar = !resolved_avatar_file.is_empty();

        let prefs = read_profile_preferences(&profile_path);
        let local_state_tier = info
            .get("ai_subscription_tier")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let ai_subscription_tier = if local_state_tier > 0 {
            local_state_tier
        } else {
            prefs.pref_ai_tier.unwrap_or(0)
        };

        let (accounts, auth_status) =
            build_accounts_and_auth_status(&gaia_id, &email, &gaia_name, &hosted_domain, &prefs);

        let effective_email = if !email.is_empty() {
            email
        } else {
            accounts
                .first()
                .map(|a| a.email.clone())
                .unwrap_or_default()
        };

        let any_hd = !hosted_domain.is_empty()
            || accounts.iter().any(|a| !a.hosted_domain.is_empty());
        let has_logged_account = auth_status == "logged_in" || auth_status == "paused";
        let detected_plan = map_ai_tier_and_benefits_to_plan(
            ai_subscription_tier,
            prefs.pref_has_subscription_benefits,
            is_managed || any_hd,
            &hosted_domain,
            has_logged_account,
        );

        profiles.push(RawChromeProfile {
            directory: dir.clone(),
            name,
            gaia_name,
            email: effective_email,
            hosted_domain,
            is_managed,
            is_ephemeral,
            active_time,
            accent_color,
            avatar_file: resolved_avatar_file,
            has_avatar,
            auth_status,
            signin_pending: prefs.signin_pending || prefs.cached_auth_error,
            sync_paused: prefs.sync_paused,
            ai_subscription_tier,
            detected_plan,
            accounts,
        });
    }

    Ok(profiles)
}

pub fn read_custom_user_data_primary_profile(user_data_dir: &Path) -> Option<RawChromeProfile> {
    if !user_data_dir.is_dir() {
        return None;
    }
    if let Ok(mut profiles) = read_chrome_profiles(user_data_dir) {
        if !profiles.is_empty() {
            if let Some(pos) = profiles
                .iter()
                .position(|p| p.directory.eq_ignore_ascii_case("default"))
            {
                return Some(profiles.swap_remove(pos));
            }
            return profiles.into_iter().next();
        }
    }

    let def_dir = user_data_dir.join("Default");
    if !def_dir.is_dir() {
        return None;
    }
    let prefs = read_profile_preferences(&def_dir);
    let primary_pref = prefs.pref_accounts.first();
    let email = primary_pref
        .map(|a| a.email.clone())
        .unwrap_or_default();
    let gaia_name = primary_pref
        .map(|a| a.full_name.clone())
        .unwrap_or_default();
    let gaia_id = primary_pref
        .map(|a| a.gaia_id.clone())
        .unwrap_or_default();
    let hosted_domain = primary_pref
        .map(|a| a.hosted_domain.clone())
        .unwrap_or_default();

    let (accounts, auth_status) =
        build_accounts_and_auth_status(&gaia_id, &email, &gaia_name, &hosted_domain, &prefs);
    let effective_email = if !email.is_empty() {
        email
    } else {
        accounts.first().map(|a| a.email.clone()).unwrap_or_default()
    };
    let ai_tier = prefs.pref_ai_tier.unwrap_or(0);
    let any_hd = !hosted_domain.is_empty() || accounts.iter().any(|a| !a.hosted_domain.is_empty());
    let has_logged_account = auth_status == "logged_in" || auth_status == "paused";
    let detected_plan = map_ai_tier_and_benefits_to_plan(
        ai_tier,
        prefs.pref_has_subscription_benefits,
        any_hd,
        &hosted_domain,
        has_logged_account,
    );

    let avatar_file = if def_dir.join("Google Profile Picture.png").is_file() {
        "Google Profile Picture.png".to_string()
    } else {
        String::new()
    };
    let has_avatar = !avatar_file.is_empty();

    Some(RawChromeProfile {
        directory: "Default".to_string(),
        name: "Default".to_string(),
        gaia_name,
        email: effective_email,
        hosted_domain,
        is_managed: any_hd,
        is_ephemeral: false,
        active_time: 0.0,
        accent_color: fallback_accent_color("Default"),
        avatar_file,
        has_avatar,
        auth_status,
        signin_pending: prefs.signin_pending || prefs.cached_auth_error,
        sync_paused: prefs.sync_paused,
        ai_subscription_tier: ai_tier,
        detected_plan,
        accounts,
    })
}

fn detect_image_mime(bytes: &[u8]) -> &'static str {
    if bytes.len() >= 8 && bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        "image/png"
    } else if bytes.len() >= 3 && bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else {
        "image/png"
    }
}

pub fn load_avatar_from_dir(
    user_data_dir: &Path,
    profile_dir: &str,
    avatar_file: &str,
) -> Option<String> {
    if avatar_file.is_empty() || profile_dir.is_empty() {
        return None;
    }
    let path = user_data_dir.join(profile_dir).join(avatar_file);
    let meta = fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_AVATAR_BYTES {
        return None;
    }
    let bytes = fs::read(&path).ok()?;
    let mime = detect_image_mime(&bytes);
    let encoded = STANDARD.encode(&bytes);
    Some(format!("data:{mime};base64,{encoded}"))
}

pub fn load_avatars_batch(
    user_data_dir: &Path,
    targets: Vec<(String, String)>,
) -> HashMap<String, String> {
    let mut map = HashMap::with_capacity(targets.len());
    for (dir, file_name) in targets {
        if let Some(data_url) = load_avatar_from_dir(user_data_dir, &dir, &file_name) {
            map.insert(dir, data_url);
        }
    }
    map
}

pub fn parse_extra_args(raw: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut quote_char = '"';

    for ch in raw.chars() {
        if in_quotes {
            if ch == quote_char {
                in_quotes = false;
            } else {
                current.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            in_quotes = true;
            quote_char = ch;
        } else if ch.is_whitespace() {
            if !current.is_empty() {
                args.push(std::mem::take(&mut current));
            }
        } else {
            current.push(ch);
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

pub fn spawn_standard_profile(
    chrome_exe: &Path,
    user_data_override: &str,
    profile_dir: &str,
    incognito: bool,
    extra_args: &str,
    url: &str,
) -> Result<(), String> {
    let mut cmd = Command::new(chrome_exe);
    if !user_data_override.trim().is_empty() {
        cmd.arg(format!("--user-data-dir={}", user_data_override.trim()));
    }
    cmd.arg(format!("--profile-directory={profile_dir}"));
    if incognito {
        cmd.arg("--incognito");
    }
    for arg in parse_extra_args(extra_args) {
        cmd.arg(arg);
    }
    let clean_url = url.trim();
    if !clean_url.is_empty() {
        cmd.arg(clean_url);
    }
    cmd.spawn()
        .map_err(|e| format!("Gagal membuka Chrome untuk profil {profile_dir}: {e}"))?;
    Ok(())
}

pub fn spawn_custom_profile(
    chrome_exe: &Path,
    user_data_dir: &str,
    incognito: bool,
    extra_args: &str,
    url: &str,
) -> Result<(), String> {
    let clean_dir = user_data_dir.trim();
    if clean_dir.is_empty() {
        return Err("Path folder User Data tidak boleh kosong".to_string());
    }
    let mut cmd = Command::new(chrome_exe);
    cmd.arg(format!("--user-data-dir={clean_dir}"));
    if incognito {
        cmd.arg("--incognito");
    }
    for arg in parse_extra_args(extra_args) {
        cmd.arg(arg);
    }
    let clean_url = url.trim();
    if !clean_url.is_empty() {
        cmd.arg(clean_url);
    }
    cmd.spawn()
        .map_err(|e| format!("Gagal membuka Chrome custom ({clean_dir}): {e}"))?;
    Ok(())
}

pub fn next_profile_directory_name(user_data_dir: &Path, requested: Option<&str>) -> String {
    if let Some(name) = requested {
        let cleaned: String = name
            .trim()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == ' ' || *c == '-' || *c == '_')
            .collect();
        if !cleaned.is_empty() {
            return cleaned;
        }
    }

    let mut used = HashSet::new();
    if let Ok(entries) = fs::read_dir(user_data_dir) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                used.insert(name.to_lowercase());
            }
        }
    }
    if let Ok(profiles) = read_chrome_profiles(user_data_dir) {
        for p in profiles {
            used.insert(p.directory.to_lowercase());
        }
    }
    if let Ok(raw) = fs::read_to_string(user_data_dir.join("Local State")) {
        if let Ok(json) = serde_json::from_str::<Value>(&raw) {
            if let Some(cache) = json.pointer("/profile/info_cache").and_then(Value::as_object) {
                for dir in cache.keys() {
                    used.insert(dir.to_lowercase());
                }
            }
        }
    }

    let mut idx = 1u32;
    loop {
        let candidate = format!("Profile {idx}");
        if !used.contains(&candidate.to_lowercase()) {
            return candidate;
        }
        idx += 1;
    }
}

pub fn open_in_explorer(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("Folder tidak ditemukan: {}", path.display()));
    }
    #[cfg(windows)]
    {
        Command::new("explorer.exe")
            .arg(path)
            .spawn()
            .map_err(|e| format!("Gagal membuka Windows Explorer: {e}"))?;
    }
    #[cfg(not(windows))]
    {
        Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(|e| format!("Gagal membuka File Manager (xdg-open): {e}"))?;
    }
    Ok(())
}

pub fn remove_profile_from_local_state_json(json: &mut Value, directory: &str) -> bool {
    let mut changed = false;

    if let Some(cache) = json
        .pointer_mut("/profile/info_cache")
        .and_then(Value::as_object_mut)
    {
        if cache.remove(directory).is_some() {
            changed = true;
        }
    }

    if let Some(order) = json
        .pointer_mut("/profile/profiles_order")
        .and_then(Value::as_array_mut)
    {
        let before = order.len();
        order.retain(|v| v.as_str() != Some(directory));
        if order.len() != before {
            changed = true;
        }
    }

    if let Some(active) = json
        .pointer_mut("/profile/last_active_profiles")
        .and_then(Value::as_array_mut)
    {
        let before = active.len();
        active.retain(|v| v.as_str() != Some(directory));
        if active.len() != before {
            changed = true;
        }
    }

    if let Some(profile_obj) = json.get_mut("profile").and_then(Value::as_object_mut) {
        if profile_obj
            .get("last_used")
            .and_then(Value::as_str)
            == Some(directory)
        {
            profile_obj.insert("last_used".to_string(), Value::String("Default".to_string()));
            changed = true;
        }
    }

    changed
}

fn clear_readonly_recursive(path: &Path) {
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            perms.set_readonly(false);
            let _ = fs::set_permissions(path, perms);
        }
        if meta.is_dir() {
            if let Ok(entries) = fs::read_dir(path) {
                for entry in entries.flatten() {
                    clear_readonly_recursive(&entry.path());
                }
            }
        }
    }
}

pub fn delete_chrome_profile_on_disk(user_data_dir: &Path, directory: &str) -> Result<(), String> {
    let dir_clean = directory.trim();
    if dir_clean.is_empty() {
        return Err("Nama folder profil tidak boleh kosong.".to_string());
    }
    if dir_clean.eq_ignore_ascii_case("default") {
        return Err("Profil Default Chrome tidak boleh dihapus.".to_string());
    }
    if dir_clean.contains("..")
        || dir_clean.contains('/')
        || dir_clean.contains('\\')
        || dir_clean.contains(':')
    {
        return Err("Nama folder profil tidak valid.".to_string());
    }

    let profile_path = user_data_dir.join(dir_clean);
    if profile_path.exists() {
        let mut last_err = String::new();
        for attempt in 0..3 {
            match fs::remove_dir_all(&profile_path) {
                Ok(()) => break,
                Err(e) => {
                    last_err = e.to_string();
                    clear_readonly_recursive(&profile_path);
                    if attempt < 2 {
                        std::thread::sleep(std::time::Duration::from_millis(250));
                    }
                }
            }
        }
        if profile_path.exists() {
            return Err(format!(
                "Gagal menghapus folder profil '{dir_clean}'. Pastikan jendela Chrome untuk profil ini sudah ditutup lalu coba lagi. ({last_err})"
            ));
        }
    }

    let local_state_path = user_data_dir.join("Local State");
    if local_state_path.is_file() {
        let raw = fs::read_to_string(&local_state_path)
            .map_err(|e| format!("Gagal membaca Local State: {e}"))?;
        let mut json: Value = serde_json::from_str(&raw)
            .map_err(|e| format!("Format JSON Local State tidak valid: {e}"))?;

        if remove_profile_from_local_state_json(&mut json, dir_clean) {
            let serialized = serde_json::to_string(&json)
                .map_err(|e| format!("Gagal serialisasi Local State: {e}"))?;
            let tmp_path = user_data_dir.join("Local State.cb.tmp");
            fs::write(&tmp_path, &serialized)
                .map_err(|e| format!("Gagal menulis Local State sementara: {e}"))?;
            if fs::rename(&tmp_path, &local_state_path).is_err() {
                let _ = fs::remove_file(&tmp_path);
                fs::write(&local_state_path, &serialized)
                    .map_err(|e| format!("Gagal memperbarui Local State: {e}"))?;
            }
        }
    }

    Ok(())
}

fn is_valid_profile_dir_name(directory: &str) -> Result<String, String> {
    let dir_clean = directory.trim();
    if dir_clean.is_empty() {
        return Err("Nama folder profil tidak boleh kosong.".to_string());
    }
    if dir_clean.contains("..")
        || dir_clean.contains('/')
        || dir_clean.contains('\\')
        || dir_clean.contains(':')
    {
        return Err("Nama folder profil tidak valid.".to_string());
    }
    Ok(dir_clean.to_string())
}

fn is_reparse_point(path: &Path) -> bool {
    #[cfg(windows)]
    {
        fs::symlink_metadata(path)
            .map(|m| (m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0)
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        fs::symlink_metadata(path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
    }
}

fn write_json_atomic(path: &Path, json: &Value) -> Result<(), String> {
    let serialized = serde_json::to_string(json)
        .map_err(|e| format!("Gagal serialisasi JSON ({}): {e}", path.display()))?;
    let tmp_path = path.with_extension("cb.tmp");
    fs::write(&tmp_path, &serialized)
        .map_err(|e| format!("Gagal menulis file sementara ({}): {e}", tmp_path.display()))?;
    if fs::rename(&tmp_path, path).is_err() {
        let _ = fs::remove_file(&tmp_path);
        fs::write(path, &serialized)
            .map_err(|e| format!("Gagal menyimpan file ({}): {e}", path.display()))?;
    }
    Ok(())
}

/// Tulis konfigurasi proxy lokal ChromeBox langsung ke `Preferences` profil
/// agar tetap memakai default `--user-data-dir` (aman untuk App-Bound Encryption v20).
pub fn set_profile_preferences_proxy(
    user_data_dir: &Path,
    profile_dir: &str,
    local_port: u16,
) -> Result<(), String> {
    let dir_clean = is_valid_profile_dir_name(profile_dir)?;
    let profile_path = user_data_dir.join(&dir_clean);
    if !profile_path.exists() {
        fs::create_dir_all(&profile_path)
            .map_err(|e| format!("Gagal membuat folder profil '{dir_clean}': {e}"))?;
    }

    let pref_path = profile_path.join("Preferences");
    let mut json = if pref_path.is_file() {
        let raw = fs::read_to_string(&pref_path)
            .map_err(|e| format!("Gagal membaca Preferences profil '{dir_clean}': {e}"))?;
        serde_json::from_str::<Value>(&raw)
            .map_err(|e| format!("Format Preferences profil '{dir_clean}' tidak valid: {e}"))?
    } else {
        Value::Object(serde_json::Map::new())
    };

    let Some(root) = json.as_object_mut() else {
        return Err(format!(
            "Struktur root Preferences profil '{dir_clean}' bukan objek JSON."
        ));
    };

    root.insert(
        "proxy".to_string(),
        serde_json::json!({
            "mode": "fixed_servers",
            "server": format!("http://127.0.0.1:{local_port}"),
            "bypass_list": CHROMEBOX_PROXY_BYPASS_LIST
        }),
    );

    write_json_atomic(&pref_path, &json)
}

fn is_chromebox_local_proxy_entry(proxy_val: Option<&Value>) -> bool {
    let Some(obj) = proxy_val.and_then(Value::as_object) else {
        return false;
    };
    let Some(server) = obj.get("server").and_then(Value::as_str) else {
        return false;
    };
    let s = server.trim();
    s.starts_with("http://127.0.0.1:") || s.starts_with("127.0.0.1:")
}

/// Hapus blok `"proxy"` dari `Preferences` hanya jika berasal dari relay lokal ChromeBox (`127.0.0.1:*`).
pub fn clear_profile_preferences_proxy(
    user_data_dir: &Path,
    profile_dir: &str,
) -> Result<bool, String> {
    let dir_clean = is_valid_profile_dir_name(profile_dir)?;
    let pref_path = user_data_dir.join(&dir_clean).join("Preferences");
    if !pref_path.is_file() {
        return Ok(false);
    }

    let raw = fs::read_to_string(&pref_path)
        .map_err(|e| format!("Gagal membaca Preferences profil '{dir_clean}': {e}"))?;
    let mut json: Value = serde_json::from_str(&raw)
        .map_err(|e| format!("Format Preferences profil '{dir_clean}' tidak valid: {e}"))?;

    let Some(root) = json.as_object_mut() else {
        return Ok(false);
    };
    if !is_chromebox_local_proxy_entry(root.get("proxy")) {
        return Ok(false);
    }

    root.remove("proxy");
    write_json_atomic(&pref_path, &json)?;
    Ok(true)
}

/// Bersihkan sisa konfigurasi relay lokal ChromeBox di seluruh folder profil standar
/// agar tidak ada port mati (`127.0.0.1:<port>`) saat ChromeBox ditutup atau dimulai ulang.
pub fn clear_all_chromebox_profile_proxies(user_data_dir: &Path) {
    let Ok(entries) = fs::read_dir(user_data_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() || !path.join("Preferences").is_file() {
            continue;
        }
        if let Some(name) = entry.file_name().to_str() {
            let _ = clear_profile_preferences_proxy(user_data_dir, name);
        }
    }
}

/// Hapus aman sisa folder `shadow_proxy_sessions` dari versi lama.
/// Memutuskan junction NTFS dengan `fs::remove_dir` terlebih dahulu agar profil asli tetap utuh.
pub fn cleanup_all_shadow_proxy_dirs(shadow_root: &Path) {
    if !shadow_root.is_dir() {
        return;
    }

    if let Ok(subs) = fs::read_dir(shadow_root) {
        for sub_entry in subs.flatten() {
            let sub = sub_entry.path();
            if is_reparse_point(&sub) {
                let _ = fs::remove_dir(&sub);
                continue;
            }
            if !sub.is_dir() {
                let _ = fs::remove_file(&sub);
                continue;
            }

            if let Ok(items) = fs::read_dir(&sub) {
                for item in items.flatten() {
                    let p = item.path();
                    if is_reparse_point(&p) && fs::remove_dir(&p).is_err() {
                        break;
                    }
                }
            }

            let still_has_reparse = fs::read_dir(&sub)
                .ok()
                .map(|it| it.flatten().any(|e| is_reparse_point(&e.path())))
                .unwrap_or(true);
            if !still_has_reparse {
                let _ = fs::remove_dir_all(&sub);
            }
        }
    }

    if fs::read_dir(shadow_root)
        .map(|mut it| it.next().is_none())
        .unwrap_or(false)
    {
        let _ = fs::remove_dir(shadow_root);
    }
}

#[cfg(not(windows))]
fn collect_chrome_open_paths() -> HashSet<PathBuf> {
    let mut open_paths = HashSet::new();
    let Ok(proc_entries) = fs::read_dir("/proc") else {
        return open_paths;
    };
    for pid_entry in proc_entries.flatten() {
        let Some(pid_name) = pid_entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if !pid_name.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let proc_dir = pid_entry.path();
        let Ok(cmdline_bytes) = fs::read(proc_dir.join("cmdline")) else {
            continue;
        };
        let first_arg = cmdline_bytes
            .split(|&b| b == 0)
            .next()
            .map(|s| String::from_utf8_lossy(s).to_ascii_lowercase())
            .unwrap_or_default();
        if !first_arg.contains("chrome") && !first_arg.contains("chromium") {
            continue;
        }
        let Ok(fd_entries) = fs::read_dir(proc_dir.join("fd")) else {
            continue;
        };
        for fd_entry in fd_entries.flatten() {
            if let Ok(target) = fs::read_link(fd_entry.path()) {
                open_paths.insert(target);
            }
        }
    }
    open_paths
}

#[cfg(not(windows))]
fn profile_cookies_open_in_set(
    open_paths: &HashSet<PathBuf>,
    user_data_dir: &Path,
    profile_dir: &str,
) -> bool {
    let Ok(dir_clean) = is_valid_profile_dir_name(profile_dir) else {
        return false;
    };
    let prof_dir = user_data_dir.join(&dir_clean);
    for candidate in [prof_dir.join("Network").join("Cookies"), prof_dir.join("Cookies")] {
        if !candidate.exists() {
            continue;
        }
        let canon = fs::canonicalize(&candidate).unwrap_or(candidate);
        if open_paths.contains(&canon) {
            return true;
        }
    }
    false
}

/// Cek apakah profil Chrome sedang di-load di memori Chrome (ditandai file `Network/Cookies` terkunci / dibuka).
pub fn is_profile_loaded_in_chrome(user_data_dir: &Path, profile_dir: &str) -> bool {
    #[cfg(windows)]
    {
        let Ok(dir_clean) = is_valid_profile_dir_name(profile_dir) else {
            return false;
        };
        let cookies_path = user_data_dir
            .join(&dir_clean)
            .join("Network")
            .join("Cookies");
        if !cookies_path.is_file() {
            return false;
        }
        match fs::OpenOptions::new().read(true).open(&cookies_path) {
            Ok(_) => false,
            Err(e) => {
                e.kind() == std::io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(32)
            }
        }
    }
    #[cfg(not(windows))]
    {
        let open_paths = collect_chrome_open_paths();
        profile_cookies_open_in_set(&open_paths, user_data_dir, profile_dir)
    }
}

/// Tutup proses Chrome (termasuk mode background) dengan aman sampai file profil tidak lagi terkunci.
pub fn close_chrome_until_profile_unlocked(
    user_data_dir: &Path,
    profile_dir: &str,
) -> Result<(), String> {
    if !is_profile_loaded_in_chrome(user_data_dir, profile_dir) {
        return Ok(());
    }

    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/IM", "chrome.exe"])
            .output();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("pkill")
            .args(["-TERM", "-f", "chrome|chromium"])
            .output();
    }

    let graceful_deadline = Instant::now() + Duration::from_millis(2500);
    while Instant::now() < graceful_deadline {
        if !is_profile_loaded_in_chrome(user_data_dir, profile_dir) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(200));
    }

    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/F", "/IM", "chrome.exe"])
            .output();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("pkill")
            .args(["-KILL", "-f", "chrome|chromium"])
            .output();
    }

    let force_deadline = Instant::now() + Duration::from_millis(3000);
    while Instant::now() < force_deadline {
        if !is_profile_loaded_in_chrome(user_data_dir, profile_dir) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(150));
    }

    Err(format!(
        "Chrome masih mengunci profil '{profile_dir}'. Tutup proses Chrome lalu coba lagi."
    ))
}

/* ---------------- Active Window Detection & Focus via AUMID ---------------- */

#[cfg(windows)]
const PKEY_APP_USER_MODEL_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3),
    pid: 5,
};

#[cfg(windows)]
struct ChromeWindowInfo {
    hwnd: isize,
    aumid: String,
}

#[cfg_attr(not(windows), allow(dead_code))]
fn sanitize_aumid_segment(raw: &str) -> String {
    raw.chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

#[cfg_attr(not(windows), allow(dead_code))]
fn aumid_matches_custom_udd(aumid: &str, custom_udd_dir: &str) -> bool {
    let trimmed = custom_udd_dir.trim();
    if trimmed.is_empty() {
        return false;
    }
    let udd_slug = Path::new(trimmed)
        .file_name()
        .and_then(|s| s.to_str())
        .map(sanitize_aumid_segment)
        .unwrap_or_default();
    if udd_slug.is_empty() {
        return false;
    }
    let parts: Vec<&str> = aumid.split('.').collect();
    if parts.len() < 2 || !parts[0].to_ascii_lowercase().starts_with("chrome") {
        return false;
    }
    parts[1..]
        .iter()
        .any(|seg| seg.eq_ignore_ascii_case(&udd_slug))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn aumid_matches_standard_profile(
    aumid: &str,
    real_udd: &Path,
    profile_dir: &str,
    custom_udds: &[String],
) -> bool {
    if custom_udds
        .iter()
        .any(|c| aumid_matches_custom_udd(aumid, c))
    {
        return false;
    }

    let parts: Vec<&str> = aumid.split('.').collect();
    if parts.is_empty() || !parts[0].to_ascii_lowercase().starts_with("chrome") {
        return false;
    }

    let udd_slug = real_udd
        .file_name()
        .and_then(|s| s.to_str())
        .map(sanitize_aumid_segment)
        .unwrap_or_default();
    let prof_slug = sanitize_aumid_segment(profile_dir);
    if prof_slug.is_empty() {
        return false;
    }

    if profile_dir.eq_ignore_ascii_case("Default") {
        if parts.len() == 1 {
            return true;
        }
        if parts.len() == 2 {
            return parts[1].eq_ignore_ascii_case("Default")
                || (!udd_slug.is_empty() && parts[1].eq_ignore_ascii_case(&udd_slug));
        }
        return parts[parts.len() - 1].eq_ignore_ascii_case("Default")
            && !udd_slug.is_empty()
            && parts[parts.len() - 2].eq_ignore_ascii_case(&udd_slug);
    }

    parts.len() >= 2 && parts[parts.len() - 1].eq_ignore_ascii_case(&prof_slug)
}

#[cfg(windows)]
struct ComGuard(bool);
#[cfg(windows)]
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

#[cfg(windows)]
unsafe extern "system" fn enum_chrome_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }
    let mut cls_buf = [0u16; 128];
    let cls_len = GetClassNameW(hwnd, &mut cls_buf);
    if cls_len <= 0 {
        return BOOL(1);
    }
    let cls_name = String::from_utf16_lossy(&cls_buf[..cls_len as usize]);
    if cls_name != "Chrome_WidgetWin_1" {
        return BOOL(1);
    }
    if GetWindowTextLengthW(hwnd) <= 0 {
        return BOOL(1);
    }

    let Ok(store) = SHGetPropertyStoreForWindow::<IPropertyStore>(hwnd) else {
        return BOOL(1);
    };
    let Ok(mut pv): windows::core::Result<PROPVARIANT> = store.GetValue(&PKEY_APP_USER_MODEL_ID)
    else {
        return BOOL(1);
    };
    let aumid = {
        let vt = pv.Anonymous.Anonymous.vt;
        if vt == VT_LPWSTR {
            let pwsz = pv.Anonymous.Anonymous.Anonymous.pwszVal;
            if pwsz.is_null() {
                String::new()
            } else {
                pwsz.to_string().unwrap_or_default().trim().to_string()
            }
        } else if vt == VT_BSTR {
            pv.Anonymous
                .Anonymous
                .Anonymous
                .bstrVal
                .to_string()
                .trim()
                .to_string()
        } else {
            String::new()
        }
    };
    let _ = PropVariantClear(&mut pv);
    if !aumid.is_empty() {
        let out = &mut *(lparam.0 as *mut Vec<ChromeWindowInfo>);
        out.push(ChromeWindowInfo {
            hwnd: hwnd.0 as isize,
            aumid,
        });
    }
    BOOL(1)
}

#[cfg(windows)]
fn list_visible_chrome_windows() -> Vec<ChromeWindowInfo> {
    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let should_uninit = hr == S_OK || hr == S_FALSE;
    if !should_uninit && hr != RPC_E_CHANGED_MODE {
        return Vec::new();
    }
    let _com = ComGuard(should_uninit);

    let mut windows = Vec::new();
    let ptr = (&mut windows as *mut Vec<ChromeWindowInfo>) as isize;
    unsafe {
        let _ = EnumWindows(Some(enum_chrome_windows_proc), LPARAM(ptr));
    }
    windows
}

#[cfg(windows)]
fn focus_hwnd(hwnd_raw: isize) -> bool {
    let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return false;
        }
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }

        let mut pid = 0u32;
        let target_tid = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid != 0 {
            let _ = AllowSetForegroundWindow(pid);
        }

        let _ = BringWindowToTop(hwnd);
        if SetForegroundWindow(hwnd).as_bool() {
            return true;
        }

        let fg = GetForegroundWindow();
        let fg_tid = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let cur_tid = GetCurrentThreadId();
        let attached_fg = fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
        let attached_target =
            target_tid != 0 && target_tid != cur_tid && AttachThreadInput(cur_tid, target_tid, true).as_bool();

        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);

        if attached_target {
            let _ = AttachThreadInput(cur_tid, target_tid, false);
        }
        if attached_fg {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
        true
    }
}

pub fn find_open_chrome_profiles(
    real_udd: &Path,
    standard_dirs: &[String],
    custom_profiles: &[(String, String)],
) -> (Vec<String>, Vec<String>) {
    #[cfg(windows)]
    {
        let windows = list_visible_chrome_windows();
        if windows.is_empty() {
            return (Vec::new(), Vec::new());
        }

        let custom_udds: Vec<String> = custom_profiles.iter().map(|(_, u)| u.clone()).collect();
        let mut open_std = Vec::new();
        let mut seen_std = HashSet::new();
        let mut open_custom = Vec::new();
        let mut seen_custom = HashSet::new();

        for win in &windows {
            for (id, udd) in custom_profiles {
                if aumid_matches_custom_udd(&win.aumid, udd) && seen_custom.insert(id.clone()) {
                    open_custom.push(id.clone());
                }
            }
            for dir in standard_dirs {
                if aumid_matches_standard_profile(&win.aumid, real_udd, dir, &custom_udds)
                    && seen_std.insert(dir.clone())
                {
                    open_std.push(dir.clone());
                }
            }
        }

        (open_std, open_custom)
    }

    #[cfg(not(windows))]
    {
        let open_paths = collect_chrome_open_paths();
        if open_paths.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let open_std = standard_dirs
            .iter()
            .filter(|dir| profile_cookies_open_in_set(&open_paths, real_udd, dir))
            .cloned()
            .collect();
        let open_custom = custom_profiles
            .iter()
            .filter(|(_, udd)| profile_cookies_open_in_set(&open_paths, Path::new(udd), "Default"))
            .map(|(id, _)| id.clone())
            .collect();
        (open_std, open_custom)
    }
}

#[cfg(windows)]
pub fn find_existing_standard_profile_hwnd(
    real_udd: &Path,
    profile_dir: &str,
    custom_udds: &[String],
) -> Option<isize> {
    let windows = list_visible_chrome_windows();
    for win in windows {
        if aumid_matches_standard_profile(&win.aumid, real_udd, profile_dir, custom_udds) {
            return Some(win.hwnd);
        }
    }
    None
}

#[cfg(windows)]
pub fn find_existing_custom_profile_hwnd(custom_udd_dir: &str) -> Option<isize> {
    let windows = list_visible_chrome_windows();
    for win in windows {
        if aumid_matches_custom_udd(&win.aumid, custom_udd_dir) {
            return Some(win.hwnd);
        }
    }
    None
}

pub fn focus_existing_standard_profile(
    real_udd: &Path,
    profile_dir: &str,
    custom_udds: &[String],
) -> bool {
    #[cfg(windows)]
    {
        if let Some(hwnd) = find_existing_standard_profile_hwnd(real_udd, profile_dir, custom_udds)
        {
            return focus_hwnd(hwnd);
        }
        false
    }
    #[cfg(not(windows))]
    {
        let _ = (real_udd, profile_dir, custom_udds);
        false
    }
}

pub fn focus_existing_custom_profile(custom_udd_dir: &str) -> bool {
    #[cfg(windows)]
    {
        if let Some(hwnd) = find_existing_custom_profile_hwnd(custom_udd_dir) {
            return focus_hwnd(hwnd);
        }
        false
    }
    #[cfg(not(windows))]
    {
        let _ = custom_udd_dir;
        false
    }
}

fn is_extension_disabled(entry: &Value) -> bool {
    if entry.get("state").and_then(Value::as_i64) == Some(0) {
        return true;
    }
    match entry.get("disable_reasons") {
        Some(Value::Array(arr)) if !arr.is_empty() => true,
        Some(Value::Number(n)) if n.as_i64().unwrap_or(0) != 0 => true,
        _ => false,
    }
}

/// Deteksi ekstensi Chrome yang masih aktif mengontrol `proxy` (prioritas lebih tinggi dari `Preferences`),
/// seperti Proxy Switcher & VPN yang bisa menimpa proxy ChromeBox.
pub fn detect_conflicting_proxy_extensions(user_data_dir: &Path, profile_dir: &str) -> Vec<String> {
    let Ok(dir_clean) = is_valid_profile_dir_name(profile_dir) else {
        return Vec::new();
    };
    let prof_path = user_data_dir.join(&dir_clean);
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for file_name in ["Secure Preferences", "Preferences"] {
        let fp = prof_path.join(file_name);
        let Ok(raw) = fs::read_to_string(&fp) else {
            continue;
        };
        let Ok(json) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let Some(settings) = json.pointer("/extensions/settings").and_then(Value::as_object) else {
            continue;
        };

        for (ext_id, entry) in settings {
            if seen.contains(ext_id) {
                continue;
            }
            let Some(proxy_obj) = entry.pointer("/preferences/proxy").and_then(Value::as_object) else {
                continue;
            };
            let has_path = entry
                .get("path")
                .and_then(Value::as_str)
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false);
            if !has_path || is_extension_disabled(entry) {
                continue;
            }
            seen.insert(ext_id.clone());

            let raw_name = entry
                .pointer("/manifest/name")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let display_name = if raw_name.is_empty() || raw_name.starts_with("__MSG_") {
                ext_id.as_str()
            } else {
                raw_name
            };
            let mode = proxy_obj
                .get("mode")
                .and_then(Value::as_str)
                .unwrap_or("custom");
            out.push(format!("{display_name} ({mode})"));
        }
    }

    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_varint(mut v: u64, out: &mut Vec<u8>) {
        loop {
            let mut b = (v & 0x7F) as u8;
            v >>= 7;
            if v != 0 {
                b |= 0x80;
            }
            out.push(b);
            if v == 0 {
                break;
            }
        }
    }

    fn push_str(field: u64, s: &str, out: &mut Vec<u8>) {
        encode_varint((field << 3) | 2, out);
        encode_varint(s.len() as u64, out);
        out.extend_from_slice(s.as_bytes());
    }

    fn push_varint(field: u64, v: u64, out: &mut Vec<u8>) {
        encode_varint(field << 3, out);
        encode_varint(v, out);
    }

    #[test]
    fn test_parse_extra_args_with_quotes() {
        let parsed = parse_extra_args(r#"--proxy-server="http://127.0.0.1:8080" --lang=id --start-maximized"#);
        assert_eq!(
            parsed,
            vec![
                "--proxy-server=http://127.0.0.1:8080",
                "--lang=id",
                "--start-maximized"
            ]
        );
    }

    #[test]
    fn test_argb_to_hex_filters_near_black() {
        let black = Value::from(-16777216i64);
        assert_eq!(argb_to_hex(Some(&black)), None);

        let blue = Value::from(-12888074i64);
        assert_eq!(argb_to_hex(Some(&blue)), Some("#3B57F6".to_string()));
    }

    #[test]
    fn test_decode_multi_account_proto() {
        let mut msg1 = Vec::new();
        push_str(2, "Akun Satu", &mut msg1);
        push_str(3, "satu@gmail.com", &mut msg1);
        push_varint(5, 1, &mut msg1);
        push_varint(7, 0, &mut msg1);
        push_varint(9, 1, &mut msg1);

        let mut msg2 = Vec::new();
        push_str(2, "Akun Dua", &mut msg2);
        push_str(3, "dua@gmail.com", &mut msg2);
        push_varint(7, 1, &mut msg2);
        push_varint(9, 0, &mut msg2);

        let mut msg3 = Vec::new();
        push_str(2, "Akun Tiga", &mut msg3);
        push_str(3, "tiga@gmail.com", &mut msg3);
        push_varint(9, 0, &mut msg3);
        push_varint(14, 1, &mut msg3);

        let mut root = Vec::new();
        for m in [msg1, msg2, msg3] {
            encode_varint((1 << 3) | 2, &mut root);
            encode_varint(m.len() as u64, &mut root);
            root.extend_from_slice(&m);
        }

        let b64 = STANDARD.encode(&root);
        let decoded = decode_list_accounts_proto(&b64);
        assert_eq!(decoded.len(), 3);
        assert_eq!(decoded[0].email, "satu@gmail.com");
        assert!(decoded[0].valid_session && !decoded[0].signed_out);
        assert_eq!(decoded[1].email, "dua@gmail.com");
        assert!(!decoded[1].valid_session && !decoded[1].signed_out);
        assert_eq!(decoded[2].email, "tiga@gmail.com");
        assert!(decoded[2].signed_out);
    }

    #[test]
    fn test_map_ai_tier_labels() {
        assert_eq!(map_ai_tier_to_plan(1, false, "", true), "AI Pro");
        assert_eq!(map_ai_tier_to_plan(2, false, "", true), "AI Ultra");
        assert_eq!(map_ai_tier_to_plan(3, false, "", true), "AI Plus");
        assert_eq!(map_ai_tier_to_plan(0, true, "corp.id", true), "Workspace");
        assert_eq!(map_ai_tier_to_plan(0, false, "", true), "Free");
        assert_eq!(map_ai_tier_to_plan(0, false, "", false), "");
    }

    #[test]
    fn test_map_ai_tier_and_benefits_fallback() {
        assert_eq!(
            map_ai_tier_and_benefits_to_plan(0, true, false, "", true),
            "Google One"
        );
        assert_eq!(
            map_ai_tier_and_benefits_to_plan(1, true, false, "", true),
            "AI Pro"
        );
    }

    #[test]
    fn test_real_local_state_auth_plans_and_multi_accounts() {
        if let Ok(dir) = resolve_user_data_dir("") {
            if !dir.join("Local State").is_file() {
                return;
            }
            let profiles = read_chrome_profiles(&dir).expect("Local State should parse");
            assert!(!profiles.is_empty(), "Expected at least one Chrome profile");
            let logged_in = profiles.iter().filter(|p| p.auth_status == "logged_in").count();
            let paused = profiles.iter().filter(|p| p.auth_status == "paused").count();
            let logged_out = profiles.iter().filter(|p| p.auth_status == "logged_out").count();
            let with_plan = profiles.iter().filter(|p| p.ai_subscription_tier > 0).count();
            let multi = profiles.iter().filter(|p| p.accounts.len() >= 2).count();
            assert_eq!(logged_in + paused + logged_out, profiles.len());
            assert!(logged_in > 0, "Expected logged-in profiles");
            assert!(with_plan > 0, "Expected at least one paid AI plan profile");
            assert!(multi > 0, "Expected at least one multi-account profile");
        }
    }

    #[test]
    fn test_delete_profile_rejects_default_and_traversal() {
        let dummy = PathBuf::from(r"d:\chromeBox\nonexistent_user_data");
        assert!(delete_chrome_profile_on_disk(&dummy, "").is_err());
        assert!(delete_chrome_profile_on_disk(&dummy, "Default").is_err());
        assert!(delete_chrome_profile_on_disk(&dummy, "default").is_err());
        assert!(delete_chrome_profile_on_disk(&dummy, "../Profile 1").is_err());
        assert!(delete_chrome_profile_on_disk(&dummy, r"a\b").is_err());
        assert!(delete_chrome_profile_on_disk(&dummy, "C:Profile 1").is_err());
    }

    #[test]
    fn test_remove_profile_from_local_state_json() {
        let mut json: Value = serde_json::json!({
            "profile": {
                "info_cache": {
                    "Default": { "name": "Person 1" },
                    "Profile 9": { "name": "Temp" }
                },
                "profiles_order": ["Default", "Profile 9"],
                "last_active_profiles": ["Profile 9", "Default"],
                "last_used": "Profile 9"
            }
        });

        assert!(remove_profile_from_local_state_json(&mut json, "Profile 9"));
        assert!(json.pointer("/profile/info_cache/Profile 9").is_none());
        assert!(json.pointer("/profile/info_cache/Default").is_some());
        assert_eq!(
            json.pointer("/profile/profiles_order"),
            Some(&serde_json::json!(["Default"]))
        );
        assert_eq!(
            json.pointer("/profile/last_active_profiles"),
            Some(&serde_json::json!(["Default"]))
        );
        assert_eq!(
            json.pointer("/profile/last_used"),
            Some(&serde_json::json!("Default"))
        );
        assert!(!remove_profile_from_local_state_json(&mut json, "Profile 9"));
    }

    #[test]
    fn test_read_chrome_profiles_skips_missing_folders() {
        let base = std::env::temp_dir().join(format!("cb_test_ghost_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("Profile 1")).expect("create Profile 1 dir");

        let local_state = serde_json::json!({
            "profile": {
                "info_cache": {
                    "Profile 1": { "name": "Aktif" },
                    "Profile 2": { "name": "Hantu Terhapus" }
                }
            }
        });
        fs::write(
            base.join("Local State"),
            serde_json::to_string(&local_state).unwrap(),
        )
        .expect("write Local State");

        let profiles = read_chrome_profiles(&base).expect("read_chrome_profiles should succeed");
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].directory, "Profile 1");
        assert_eq!(profiles[0].name, "Aktif");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_profile_preferences_proxy_set_and_clear_preserves_other_keys() {
        let base = std::env::temp_dir().join(format!("cb_test_pref_proxy_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let prof = base.join("Profile 176");
        fs::create_dir_all(&prof).unwrap();
        fs::write(
            prof.join("Preferences"),
            r#"{"account_info":[{"email":"demo@gmail.com"}],"gaia_cookie":{"last_list_accounts_binary_data":"abc"}}"#,
        )
        .unwrap();

        set_profile_preferences_proxy(&base, "Profile 176", 45678).unwrap();
        let after_set: Value =
            serde_json::from_str(&fs::read_to_string(prof.join("Preferences")).unwrap()).unwrap();
        assert_eq!(after_set.pointer("/proxy/mode"), Some(&Value::String("fixed_servers".into())));
        assert_eq!(
            after_set.pointer("/proxy/server"),
            Some(&Value::String("http://127.0.0.1:45678".into()))
        );
        assert_eq!(
            after_set.pointer("/account_info/0/email"),
            Some(&Value::String("demo@gmail.com".into()))
        );

        assert!(clear_profile_preferences_proxy(&base, "Profile 176").unwrap());
        let after_clear: Value =
            serde_json::from_str(&fs::read_to_string(prof.join("Preferences")).unwrap()).unwrap();
        assert!(after_clear.get("proxy").is_none());
        assert_eq!(
            after_clear.pointer("/gaia_cookie/last_list_accounts_binary_data"),
            Some(&Value::String("abc".into()))
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_clear_profile_preferences_proxy_ignores_external_proxy() {
        let base = std::env::temp_dir().join(format!("cb_test_ext_proxy_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let prof = base.join("Profile 99");
        fs::create_dir_all(&prof).unwrap();
        fs::write(
            prof.join("Preferences"),
            r#"{"proxy":{"mode":"fixed_servers","server":"http://10.0.0.5:8080"}}"#,
        )
        .unwrap();

        assert!(!clear_profile_preferences_proxy(&base, "Profile 99").unwrap());
        let parsed: Value =
            serde_json::from_str(&fs::read_to_string(prof.join("Preferences")).unwrap()).unwrap();
        assert_eq!(
            parsed.pointer("/proxy/server"),
            Some(&Value::String("http://10.0.0.5:8080".into()))
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_is_profile_loaded_in_chrome_unlocked() {
        let base = std::env::temp_dir().join(format!("cb_test_unlocked_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let net = base.join("Profile 155").join("Network");
        fs::create_dir_all(&net).unwrap();
        fs::write(net.join("Cookies"), b"SQLite format 3\0").unwrap();

        assert!(!is_profile_loaded_in_chrome(&base, "Profile 155"));

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(windows)]
    #[test]
    fn test_aumid_matching_standard_and_custom_profiles() {
        let real_udd = Path::new(r"C:\Users\demo\AppData\Local\Google\Chrome\User Data");
        let customs = vec![r"C:\Users\demo\AppData\Roaming\cb_def_aumid_61mudky7".to_string()];

        assert!(aumid_matches_standard_profile("Chrome", real_udd, "Default", &customs));
        assert!(aumid_matches_standard_profile(
            "Chrome.UserData.Default",
            real_udd,
            "Default",
            &customs
        ));
        assert!(aumid_matches_standard_profile(
            "Chrome.UserData.Profile155",
            real_udd,
            "Profile 155",
            &customs
        ));
        assert!(aumid_matches_standard_profile(
            "Chrome.Profile155",
            real_udd,
            "Profile 155",
            &customs
        ));
        assert!(!aumid_matches_standard_profile(
            "Chrome.UserData.Profile155",
            real_udd,
            "Profile 15",
            &customs
        ));

        assert!(aumid_matches_custom_udd(
            "Chrome.cbdefaumid61mudky7.Default",
            &customs[0]
        ));
        assert!(!aumid_matches_standard_profile(
            "Chrome.cbdefaumid61mudky7.Default",
            real_udd,
            "Default",
            &customs
        ));
    }

    #[test]
    fn test_detect_conflicting_proxy_extensions() {
        let base = std::env::temp_dir().join(format!("cb_test_ext_conflict_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let prof = base.join("Profile 130");
        fs::create_dir_all(&prof).unwrap();

        let sec_prefs = serde_json::json!({
            "extensions": {
                "settings": {
                    "ext_enabled": {
                        "path": "ext_enabled\\1.0_0",
                        "disable_reasons": [],
                        "manifest": { "name": "Proxy Switcher and Manager" },
                        "preferences": { "proxy": { "mode": "direct" } }
                    },
                    "ext_disabled_reason": {
                        "path": "ext_disabled\\1.0_0",
                        "disable_reasons": [1],
                        "manifest": { "name": "Disabled VPN" },
                        "preferences": { "proxy": { "mode": "fixed_servers" } }
                    },
                    "ext_disabled_state": {
                        "path": "ext_state\\1.0_0",
                        "state": 0,
                        "disable_reasons": [],
                        "manifest": { "name": "Off State VPN" },
                        "preferences": { "proxy": { "mode": "pac_script" } }
                    },
                    "ext_normal": {
                        "path": "ext_normal\\1.0_0",
                        "disable_reasons": [],
                        "manifest": { "name": "Normal Extension" },
                        "preferences": {}
                    }
                }
            }
        });
        fs::write(
            prof.join("Secure Preferences"),
            serde_json::to_string(&sec_prefs).unwrap(),
        )
        .unwrap();

        let found = detect_conflicting_proxy_extensions(&base, "Profile 130");
        assert_eq!(found, vec!["Proxy Switcher and Manager (direct)".to_string()]);

        let _ = fs::remove_dir_all(&base);
    }
}
