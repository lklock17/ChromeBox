use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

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
        return Err(format!("Path chrome.exe custom tidak ditemukan: {trimmed}"));
    }

    let mut candidates = vec![
        PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
        PathBuf::from(r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe"),
    ];
    if let Ok(local_app_data) = env::var("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local_app_data).join(r"Google\Chrome\Application\chrome.exe"));
    }

    candidates
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(|| {
            "chrome.exe tidak ditemukan di lokasi standar. Atur path manual di Pengaturan."
                .to_string()
        })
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

    let local_app_data = env::var("LOCALAPPDATA")
        .map_err(|_| "Variabel lingkungan LOCALAPPDATA tidak tersedia".to_string())?;
    let default_dir = PathBuf::from(local_app_data).join(r"Google\Chrome\User Data");
    if default_dir.is_dir() {
        Ok(default_dir)
    } else {
        Err(format!(
            "Folder User Data Chrome tidak ditemukan di {}",
            default_dir.display()
        ))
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

fn read_profile_preferences(profile_dir: &Path) -> ProfilePrefDetails {
    let mut out = ProfilePrefDetails::default();
    let pref_path = profile_dir.join("Preferences");
    let Ok(raw) = fs::read_to_string(&pref_path) else {
        return out;
    };
    let Ok(json) = serde_json::from_str::<Value>(&raw) else {
        return out;
    };

    out.signin_pending = is_nonzero_timestamp_val(json.pointer("/signin/signin_pending_start_time"));
    out.sync_paused = is_nonzero_timestamp_val(json.pointer("/signin/sync_paused_start_time"));
    out.cached_auth_error = json
        .pointer("/sync/cached_persistent_auth_error")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    out.pref_ai_tier = json
        .pointer("/account_values/sync/ai_subscription_tier")
        .or_else(|| json.pointer("/sync/ai_subscription_tier"))
        .and_then(Value::as_i64);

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

    out
}

pub fn map_ai_tier_to_plan(tier: i64, is_managed: bool, hosted_domain: &str, has_account: bool) -> String {
    match tier {
        1 => "AI Pro".to_string(),
        2 => "AI Ultra".to_string(),
        3 => "AI Plus".to_string(),
        t if t > 3 => format!("AI Plan (Tier {t})"),
        _ => {
            if is_managed || !hosted_domain.trim().is_empty() {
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
        let detected_plan = map_ai_tier_to_plan(
            ai_subscription_tier,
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

pub fn load_avatars_batch(
    user_data_dir: &Path,
    targets: Vec<(String, String)>,
) -> HashMap<String, String> {
    let mut map = HashMap::with_capacity(targets.len());
    for (dir, file_name) in targets {
        if file_name.is_empty() {
            continue;
        }
        let path = user_data_dir.join(&dir).join(&file_name);
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_AVATAR_BYTES {
            continue;
        }
        if let Ok(bytes) = fs::read(&path) {
            let mime = detect_image_mime(&bytes);
            let encoded = STANDARD.encode(&bytes);
            map.insert(dir, format!("data:{mime};base64,{encoded}"));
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
    Command::new("explorer.exe")
        .arg(path)
        .spawn()
        .map_err(|e| format!("Gagal membuka Windows Explorer: {e}"))?;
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

fn shadow_session_folder_name(profile_dir: &str) -> String {
    let mut slug: String = profile_dir
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(36)
        .collect();
    if slug.is_empty() {
        slug = "profile".to_string();
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in profile_dir.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{slug}_{:08x}", (hash & 0xFFFF_FFFF) as u32)
}

pub fn filter_local_state_for_shadow_profile(json: &mut Value, profile_dir: &str) {
    let Some(root) = json.as_object_mut() else {
        return;
    };
    let profile_entry = root
        .entry("profile")
        .or_insert_with(|| Value::Object(serde_json::Map::new()));
    if !profile_entry.is_object() {
        *profile_entry = Value::Object(serde_json::Map::new());
    }
    let profile_obj = profile_entry.as_object_mut().expect("object checked");

    let kept_info = profile_obj
        .get("info_cache")
        .and_then(Value::as_object)
        .and_then(|cache| cache.get(profile_dir).cloned());

    let mut new_cache = serde_json::Map::new();
    if let Some(info) = kept_info {
        new_cache.insert(profile_dir.to_string(), info);
    }
    profile_obj.insert("info_cache".to_string(), Value::Object(new_cache));
    profile_obj.insert(
        "profiles_order".to_string(),
        Value::Array(vec![Value::String(profile_dir.to_string())]),
    );
    profile_obj.insert(
        "last_active_profiles".to_string(),
        Value::Array(vec![Value::String(profile_dir.to_string())]),
    );
    profile_obj.insert(
        "last_used".to_string(),
        Value::String(profile_dir.to_string()),
    );
}

fn is_reparse_point(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| (m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0)
        .unwrap_or(false)
}

pub fn prepare_shadow_proxy_user_data_dir(
    shadow_root: &Path,
    real_user_data_dir: &Path,
    profile_dir: &str,
) -> Result<PathBuf, String> {
    let dir_clean = is_valid_profile_dir_name(profile_dir)?;
    let shadow_dir = shadow_root.join(shadow_session_folder_name(&dir_clean));
    fs::create_dir_all(&shadow_dir)
        .map_err(|e| format!("Gagal membuat folder sesi shadow proxy: {e}"))?;

    let real_profile_path = real_user_data_dir.join(&dir_clean);
    if !real_profile_path.exists() {
        fs::create_dir_all(&real_profile_path)
            .map_err(|e| format!("Gagal membuat folder profil asli '{dir_clean}': {e}"))?;
    }

    let first_run = shadow_dir.join("First Run");
    if !first_run.exists() {
        let _ = fs::write(&first_run, b"");
    }

    let real_local_state = real_user_data_dir.join("Local State");
    let mut local_state_json = fs::read_to_string(&real_local_state)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
    filter_local_state_for_shadow_profile(&mut local_state_json, &dir_clean);

    let shadow_local_state = shadow_dir.join("Local State");
    let serialized = serde_json::to_string(&local_state_json)
        .map_err(|e| format!("Gagal serialisasi shadow Local State: {e}"))?;
    let tmp_state = shadow_dir.join("Local State.cb.tmp");
    fs::write(&tmp_state, &serialized)
        .map_err(|e| format!("Gagal menulis shadow Local State sementara: {e}"))?;
    if fs::rename(&tmp_state, &shadow_local_state).is_err() {
        let _ = fs::remove_file(&tmp_state);
        fs::write(&shadow_local_state, &serialized)
            .map_err(|e| format!("Gagal menyimpan shadow Local State: {e}"))?;
    }

    let link_path = shadow_dir.join(&dir_clean);
    let mut need_create_junction = true;
    if fs::symlink_metadata(&link_path).is_ok() {
        if is_reparse_point(&link_path) {
            if let (Ok(canon_link), Ok(canon_real)) = (
                fs::canonicalize(&link_path),
                fs::canonicalize(&real_profile_path),
            ) {
                if canon_link == canon_real {
                    need_create_junction = false;
                }
            }
            if need_create_junction {
                fs::remove_dir(&link_path).map_err(|e| {
                    format!("Gagal memperbarui tautan profil proxy '{dir_clean}': {e}")
                })?;
            }
        } else {
            return Err(format!(
                "Folder shadow '{dir_clean}' bukan junction — dibatalkan demi keamanan data profil."
            ));
        }
    }

    if need_create_junction {
        let link_str = link_path.to_string_lossy().to_string();
        let target_str = real_profile_path.to_string_lossy().to_string();
        let out = Command::new("cmd.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/C", "mklink", "/J", &link_str, &target_str])
            .output()
            .map_err(|e| format!("Gagal menjalankan mklink /J untuk isolasi proxy: {e}"))?;
        if !out.status.success() || !link_path.exists() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            return Err(format!(
                "Gagal membuat junction proxy untuk '{dir_clean}': {stderr} {stdout}"
            ));
        }
    }

    Ok(shadow_dir)
}

pub fn cleanup_shadow_proxy_dir(shadow_root: &Path, profile_dir: &str) {
    let Ok(dir_clean) = is_valid_profile_dir_name(profile_dir) else {
        return;
    };
    let shadow_dir = shadow_root.join(shadow_session_folder_name(&dir_clean));
    if !shadow_dir.is_dir() {
        return;
    }

    // CRITICAL SAFETY: Unlink any Windows directory junction via fs::remove_dir
    // BEFORE removing any files/folders inside shadow_dir so the real profile is untouched.
    if let Ok(entries) = fs::read_dir(&shadow_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if is_reparse_point(&p) {
                if fs::remove_dir(&p).is_err() {
                    return;
                }
            }
        }
    }

    let still_has_reparse = fs::read_dir(&shadow_dir)
        .ok()
        .map(|it| it.flatten().any(|e| is_reparse_point(&e.path())))
        .unwrap_or(true);
    if still_has_reparse {
        return;
    }
    let _ = fs::remove_dir_all(&shadow_dir);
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
    fn test_real_local_state_auth_plans_and_multi_accounts() {
        if let Ok(dir) = resolve_user_data_dir("") {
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
    fn test_filter_local_state_for_shadow_profile_preserves_os_crypt_and_isolates_profile() {
        let mut json: Value = serde_json::json!({
            "os_crypt": {
                "encrypted_key": "RFBBUElfREVNTw==",
                "app_bound_encrypted_key": "QVBQX0JPVU5EX0RFTU8=",
                "audit_enabled": true
            },
            "profile": {
                "info_cache": {
                    "Default": { "name": "Utama" },
                    "Profile 176": { "name": "Target Proxy", "user_name": "demo@gmail.com" }
                },
                "profiles_order": ["Default", "Profile 176"],
                "last_active_profiles": ["Default", "Profile 176"],
                "last_used": "Default"
            }
        });

        filter_local_state_for_shadow_profile(&mut json, "Profile 176");

        assert_eq!(
            json.pointer("/os_crypt/encrypted_key"),
            Some(&Value::String("RFBBUElfREVNTw==".to_string()))
        );
        assert_eq!(
            json.pointer("/os_crypt/app_bound_encrypted_key"),
            Some(&Value::String("QVBQX0JPVU5EX0RFTU8=".to_string()))
        );
        assert_eq!(
            json.pointer("/os_crypt/audit_enabled"),
            Some(&Value::Bool(true))
        );

        let cache = json.pointer("/profile/info_cache").unwrap().as_object().unwrap();
        assert_eq!(cache.len(), 1);
        assert!(cache.contains_key("Profile 176"));
        assert!(!cache.contains_key("Default"));
        assert_eq!(
            json.pointer("/profile/profiles_order"),
            Some(&serde_json::json!(["Profile 176"]))
        );
        assert_eq!(
            json.pointer("/profile/last_active_profiles"),
            Some(&serde_json::json!(["Profile 176"]))
        );
        assert_eq!(
            json.pointer("/profile/last_used"),
            Some(&serde_json::json!("Profile 176"))
        );
    }
}
