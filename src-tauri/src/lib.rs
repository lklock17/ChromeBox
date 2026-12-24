mod auto_login;
mod bulk_create;
mod chrome;
mod forwarder;
mod logger;
mod otpcepat;
mod proxy;
mod recaptcha;
mod scanner;
mod store;
mod uia_scanner;
mod updater;

use auto_login::{
    generate_totp_now, looks_like_account_input, parse_profile_account_input, parse_totp_input,
    AutoLoginCredentials, AutoLoginJobSnapshot, AutoLoginState, ParsedAccountInput,
};
use bulk_create::{BulkCreateOptions, BulkCreateSnapshot, BulkCreateState};
use forwarder::{
    mail_check_inbox_summary, mail_create_inbox, mail_list_domains, normalize_mail_base_url,
    CreatedInbox, ForwarderJobParams, ForwarderJobSnapshot, ForwarderState, InboxCheckResult,
};
use logger::{AppLogger, LogEntry};
use otpcepat::{
    otpcepat_create_order, otpcepat_get_balance, otpcepat_get_countries, otpcepat_get_operators,
    otpcepat_get_services, otpcepat_get_special_services, otpcepat_get_status, otpcepat_set_status,
    OtpCepatCountry, OtpCepatOrder, OtpCepatOrderStatus, OtpCepatProfile, OtpCepatService,
};

use chrome::{
    cleanup_all_shadow_proxy_dirs, clear_all_chromebox_profile_proxies,
    clear_profile_preferences_proxy, close_chrome_until_profile_unlocked,
    delete_chrome_profile_on_disk, detect_conflicting_proxy_extensions, find_open_chrome_profiles,
    focus_existing_custom_profile, focus_existing_standard_profile, is_profile_loaded_in_chrome,
    load_avatar_from_dir, load_avatars_batch, next_profile_directory_name, open_in_explorer,
    read_chrome_profiles, read_custom_user_data_primary_profile, resolve_chrome_exe,
    resolve_user_data_dir, set_profile_preferences_proxy, spawn_custom_profile,
    spawn_standard_profile, GoogleAccountInfo, RawChromeProfile,
};
use proxy::{
    flashproxy_generate_proxies, flashproxy_get_fixed_ips, flashproxy_get_locations,
    flashproxy_get_overview, parse_proxy_line, parse_proxy_list, test_proxy_connection,
    FlashProxyLocations, FlashProxyOverview, ProxyRelayManager, ProxyTestResult,
};
use scanner::{build_appeal_url, percent_encode_query, ScanQueueSnapshot, ScanTarget, ScannerState};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use store::{
    ag_status_key, AccountCredential, AgStatusRecord, AppSettings, CaptchaConfig, CustomProfile, ForwarderRecord,
    MailApiConfig, OtpCepatConfig, ProfileMeta, ProxyConfig, StoreState, TotpEntry,
};
use tauri::{Manager, State};

const GMAIL_SIGNUP_URL: &str =
    "https://accounts.google.com/signup?service=mail&continue=https://mail.google.com/mail/";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileEntry {
    pub directory: String,
    pub name: String,
    pub gaia_name: String,
    pub email: String,
    pub hosted_domain: String,
    pub is_managed: bool,
    pub active_time: f64,
    pub accent_color: String,
    pub avatar_file: String,
    pub has_avatar: bool,
    pub auth_status: String,
    pub signin_pending: bool,
    pub sync_paused: bool,
    pub ai_subscription_tier: i64,
    pub detected_plan: String,
    pub plan_override: String,
    pub accounts: Vec<GoogleAccountInfo>,
    pub pinned: bool,
    pub alias: String,
    pub group: String,
    pub note: String,
    pub startup_url: String,
    pub extra_args: String,
    pub proxy_enabled: bool,
    pub proxy_raw: String,
    pub last_launched: u64,
    pub launch_count: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenProfilesSnapshot {
    pub standard: Vec<String>,
    pub custom: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchProfileResult {
    pub action: String,
    pub proxy_conflicts: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomProfileEntry {
    pub id: String,
    pub name: String,
    pub user_data_dir: String,
    pub group: String,
    pub note: String,
    pub startup_url: String,
    pub extra_args: String,
    pub proxy_enabled: bool,
    pub proxy_raw: String,
    pub plan_override: String,
    pub pinned: bool,
    pub last_launched: u64,
    pub launch_count: u32,
    pub chrome_directory: String,
    pub chrome_name: String,
    pub gaia_name: String,
    pub email: String,
    pub hosted_domain: String,
    pub is_managed: bool,
    pub active_time: f64,
    pub accent_color: String,
    pub avatar_file: String,
    pub has_avatar: bool,
    pub auth_status: String,
    pub signin_pending: bool,
    pub sync_paused: bool,
    pub ai_subscription_tier: i64,
    pub detected_plan: String,
    pub accounts: Vec<GoogleAccountInfo>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardPayload {
    pub profiles: Vec<ProfileEntry>,
    pub custom_profiles: Vec<CustomProfileEntry>,
    pub groups: Vec<String>,
    pub settings: AppSettings,
    pub proxy_config: ProxyConfig,
    pub active_relays: usize,
    pub ag_statuses: HashMap<String, AgStatusRecord>,
    pub account_plans: HashMap<String, String>,
    pub account_credentials: HashMap<String, String>,
    pub totp_entries: Vec<TotpEntry>,
    pub forwarders: HashMap<String, ForwarderRecord>,
    pub mail_api_config: MailApiConfig,
    pub otpcepat_config: OtpCepatConfig,
    pub captcha_config: CaptchaConfig,
    pub scanner: ScanQueueSnapshot,
    pub auto_login_jobs: Vec<AutoLoginJobSnapshot>,
    pub bulk_create: BulkCreateSnapshot,
    pub forwarder_jobs: Vec<ForwarderJobSnapshot>,
    pub app_version: String,
    pub extension_dir: String,
    pub chrome_exe: String,
    pub user_data_dir: String,
    pub chrome_error: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileMetaUpdate {
    pub pinned: bool,
    pub alias: String,
    pub group: String,
    pub note: String,
    pub startup_url: String,
    pub extra_args: String,
    #[serde(default)]
    pub plan_override: String,
    #[serde(default)]
    pub proxy_enabled: bool,
    #[serde(default)]
    pub proxy_raw: String,
    #[serde(default)]
    pub account_email: String,
    #[serde(default)]
    pub account_plan_override: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvatarRequest {
    #[serde(default)]
    pub key: String,
    pub directory: String,
    pub avatar_file: String,
    #[serde(default)]
    pub user_data_dir: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateProfileResult {
    pub directory: String,
    pub mode: String,
    pub email: String,
    pub job_id: Option<String>,
    pub is_custom: bool,
    pub proxy_label: String,
}

pub(crate) fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn resolve_extension_dir() -> PathBuf {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("extension"));
            // Handle running from src-tauri/target/release or debug
            if let Some(p3) = dir.parent().and_then(|p| p.parent()).and_then(|p| p.parent()) {
                candidates.push(p3.join("extension"));
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("extension"));
        if let Some(parent) = cwd.parent() {
            candidates.push(parent.join("extension"));
        }
    }
    candidates.push(PathBuf::from(r"d:\chromeBox\extension"));

    candidates
        .into_iter()
        .find(|p| p.is_dir())
        .unwrap_or_else(|| PathBuf::from(r"d:\chromeBox\extension"))
}

fn merge_profile(raw: RawChromeProfile, meta: Option<&ProfileMeta>) -> ProfileEntry {
    let m = meta.cloned().unwrap_or_default();
    ProfileEntry {
        directory: raw.directory,
        name: raw.name,
        gaia_name: raw.gaia_name,
        email: raw.email,
        hosted_domain: raw.hosted_domain,
        is_managed: raw.is_managed,
        active_time: raw.active_time,
        accent_color: raw.accent_color,
        avatar_file: raw.avatar_file,
        has_avatar: raw.has_avatar,
        auth_status: raw.auth_status,
        signin_pending: raw.signin_pending,
        sync_paused: raw.sync_paused,
        ai_subscription_tier: raw.ai_subscription_tier,
        detected_plan: raw.detected_plan,
        plan_override: m.plan_override,
        accounts: raw.accounts,
        pinned: m.pinned,
        alias: m.alias,
        group: m.group,
        note: m.note,
        startup_url: m.startup_url,
        extra_args: m.extra_args,
        proxy_enabled: m.proxy_enabled,
        proxy_raw: m.proxy_raw,
        last_launched: m.last_launched,
        launch_count: m.launch_count,
    }
}

fn merge_custom_profile(cp: CustomProfile) -> CustomProfileEntry {
    let inspected = read_custom_user_data_primary_profile(std::path::Path::new(&cp.user_data_dir));
    match inspected {
        Some(raw) => CustomProfileEntry {
            id: cp.id,
            name: cp.name,
            user_data_dir: cp.user_data_dir,
            group: cp.group,
            note: cp.note,
            startup_url: cp.startup_url,
            extra_args: cp.extra_args,
            proxy_enabled: cp.proxy_enabled,
            proxy_raw: cp.proxy_raw,
            plan_override: cp.plan_override,
            pinned: cp.pinned,
            last_launched: cp.last_launched,
            launch_count: cp.launch_count,
            chrome_directory: raw.directory,
            chrome_name: raw.name,
            gaia_name: raw.gaia_name,
            email: raw.email,
            hosted_domain: raw.hosted_domain,
            is_managed: raw.is_managed,
            active_time: raw.active_time,
            accent_color: raw.accent_color,
            avatar_file: raw.avatar_file,
            has_avatar: raw.has_avatar,
            auth_status: raw.auth_status,
            signin_pending: raw.signin_pending,
            sync_paused: raw.sync_paused,
            ai_subscription_tier: raw.ai_subscription_tier,
            detected_plan: raw.detected_plan,
            accounts: raw.accounts,
        },
        None => CustomProfileEntry {
            id: cp.id,
            name: cp.name,
            user_data_dir: cp.user_data_dir,
            group: cp.group,
            note: cp.note,
            startup_url: cp.startup_url,
            extra_args: cp.extra_args,
            proxy_enabled: cp.proxy_enabled,
            proxy_raw: cp.proxy_raw,
            plan_override: cp.plan_override,
            pinned: cp.pinned,
            last_launched: cp.last_launched,
            launch_count: cp.launch_count,
            chrome_directory: "Default".to_string(),
            chrome_name: String::new(),
            gaia_name: String::new(),
            email: String::new(),
            hosted_domain: String::new(),
            is_managed: false,
            active_time: 0.0,
            accent_color: "#10B981".to_string(),
            avatar_file: String::new(),
            has_avatar: false,
            auth_status: "logged_out".to_string(),
            signin_pending: false,
            sync_paused: false,
            ai_subscription_tier: 0,
            detected_plan: String::new(),
            accounts: Vec::new(),
        },
    }
}

pub(crate) fn format_relay_proxy_arg(local_port: u16) -> String {
    format!("--proxy-server=http://127.0.0.1:{local_port} --proxy-bypass-list=localhost;127.0.0.1")
}

fn resolve_profile_relay_port(
    relay: &ProxyRelayManager,
    profile_key: &str,
    proxy_enabled: bool,
    proxy_raw: &str,
    pool: &[String],
) -> Result<Option<u16>, String> {
    if !proxy_enabled {
        return Ok(None);
    }
    let candidate = if !proxy_raw.trim().is_empty() {
        proxy_raw.trim()
    } else {
        pool.iter()
            .map(String::as_str)
            .find(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                "Proxy aktif di profil ini, tetapi belum ada alamat proxy. Atur di menu Pengaturan → Proxy & API terlebih dahulu.".to_string()
            })?
    };
    let parsed = parse_proxy_line(candidate)?;
    let port = relay.ensure_profile_relay(profile_key, &parsed)?;
    Ok(Some(port))
}

fn resolve_profile_proxy_arg(
    relay: &ProxyRelayManager,
    profile_key: &str,
    proxy_enabled: bool,
    proxy_raw: &str,
    pool: &[String],
) -> Result<Option<String>, String> {
    Ok(
        resolve_profile_relay_port(relay, profile_key, proxy_enabled, proxy_raw, pool)?
            .map(format_relay_proxy_arg),
    )
}

fn combine_extra_args(base: &str, proxy_arg: Option<&str>) -> String {
    match (base.trim(), proxy_arg.map(str::trim).filter(|s| !s.is_empty())) {
        ("", None) => String::new(),
        (b, None) => b.to_string(),
        ("", Some(p)) => p.to_string(),
        (b, Some(p)) => format!("{b} {p}"),
    }
}

fn pick_next_pool_proxy(cfg: &mut ProxyConfig) -> Option<String> {
    let valid: Vec<String> = cfg
        .pool
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && !s.starts_with('#') && parse_proxy_line(s).is_ok())
        .collect();
    if valid.is_empty() {
        return None;
    }
    let idx = cfg.next_index % valid.len();
    cfg.next_index = (idx + 1) % valid.len();
    Some(valid[idx].clone())
}

fn sanitize_profile_dir_slug(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else if c.is_whitespace() || c == '.' || c == '@' {
                '-'
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(['-', '_']);
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

pub(crate) fn next_proxy_profile_dir(root: &PathBuf, preferred: Option<&str>, fallback_prefix: &str) -> PathBuf {
    let _ = fs::create_dir_all(root);
    if let Some(pref) = preferred {
        let slug = sanitize_profile_dir_slug(pref, fallback_prefix);
        let cand = root.join(&slug);
        if !cand.exists() {
            return cand;
        }
        let mut idx = 2u32;
        loop {
            let numbered = root.join(format!("{slug}-{idx}"));
            if !numbered.exists() {
                return numbered;
            }
            idx += 1;
        }
    }
    let mut idx = 1u32;
    loop {
        let cand = root.join(format!("{fallback_prefix}-{idx}"));
        if !cand.exists() {
            return cand;
        }
        idx += 1;
    }
}

#[tauri::command]
async fn get_dashboard_data(
    store: State<'_, Arc<StoreState>>,
    scanner: State<'_, Arc<ScannerState>>,
    auto_login: State<'_, Arc<AutoLoginState>>,
    bulk_create: State<'_, Arc<BulkCreateState>>,
    forwarder: State<'_, Arc<ForwarderState>>,
    relay: State<'_, Arc<ProxyRelayManager>>,
) -> Result<DashboardPayload, String> {
    let snapshot = {
        let state = store
            .data
            .lock()
            .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
        state.clone()
    };
    let scan_snap = scanner.snapshot();
    let login_snap = auto_login.snapshot();
    let bulk_snap = bulk_create.snapshot();
    let fwd_snap = forwarder.snapshot();
    let active_relays = relay.active_relay_count();

    tauri::async_runtime::spawn_blocking(move || {
        let chrome_exe_res = resolve_chrome_exe(&snapshot.settings.chrome_exe_override);
        let user_data_res = resolve_user_data_dir(&snapshot.settings.user_data_dir_override);

        let mut chrome_error = None;
        let chrome_exe = match &chrome_exe_res {
            Ok(p) => p.to_string_lossy().to_string(),
            Err(e) => {
                chrome_error = Some(e.clone());
                String::new()
            }
        };

        let (user_data_dir, profiles) = match user_data_res {
            Ok(dir) => {
                let dir_str = dir.to_string_lossy().to_string();
                match read_chrome_profiles(&dir) {
                    Ok(raw_list) => {
                        let merged = raw_list
                            .into_iter()
                            .map(|raw| {
                                let meta = snapshot.profiles.get(&raw.directory);
                                merge_profile(raw, meta)
                            })
                            .collect();
                        (dir_str, merged)
                    }
                    Err(e) => {
                        chrome_error = Some(e);
                        (dir_str, Vec::new())
                    }
                }
            }
            Err(e) => {
                if chrome_error.is_none() {
                    chrome_error = Some(e);
                }
                (String::new(), Vec::new())
            }
        };

        let custom_profiles = snapshot
            .custom_profiles
            .into_iter()
            .map(merge_custom_profile)
            .collect();

        let account_credentials: HashMap<String, String> = snapshot
            .account_credentials
            .into_iter()
            .filter_map(|(k, v)| {
                let formatted = v.format_pipe();
                if formatted.is_empty() {
                    None
                } else {
                    Some((k, formatted))
                }
            })
            .collect();

        DashboardPayload {
            profiles,
            custom_profiles,
            groups: snapshot.groups,
            settings: snapshot.settings,
            proxy_config: snapshot.proxy_config,
            active_relays,
            ag_statuses: snapshot.ag_statuses,
            account_plans: snapshot.account_plans,
            account_credentials,
            totp_entries: snapshot.totp_entries,
            forwarders: snapshot.forwarders,
            mail_api_config: snapshot.mail_api_config,
            otpcepat_config: snapshot.otpcepat_config,
            captcha_config: snapshot.captcha_config,
            scanner: scan_snap,
            auto_login_jobs: login_snap,
            bulk_create: bulk_snap,
            forwarder_jobs: fwd_snap,
            app_version: updater::CURRENT_VERSION.to_string(),
            extension_dir: resolve_extension_dir().to_string_lossy().to_string(),
            chrome_exe,
            user_data_dir,
            chrome_error,
        }
    })
    .await
    .map_err(|e| format!("Gagal memuat data dashboard: {e}"))
}

#[tauri::command]
async fn get_profile_avatars(
    store: State<'_, Arc<StoreState>>,
    requests: Vec<AvatarRequest>,
) -> Result<HashMap<String, String>, String> {
    let user_data_override = {
        let state = store
            .data
            .lock()
            .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
        state.settings.user_data_dir_override.clone()
    };

    let default_user_data_dir = resolve_user_data_dir(&user_data_override).ok();

    tauri::async_runtime::spawn_blocking(move || {
        let mut out = HashMap::new();
        let mut standard_targets = Vec::new();
        for r in requests {
            if !r.user_data_dir.trim().is_empty() {
                let cache_key = if r.key.trim().is_empty() {
                    r.directory.clone()
                } else {
                    r.key.clone()
                };
                if let Some(url) = load_avatar_from_dir(
                    std::path::Path::new(r.user_data_dir.trim()),
                    &r.directory,
                    &r.avatar_file,
                ) {
                    out.insert(cache_key, url);
                }
            } else {
                standard_targets.push((r.directory, r.avatar_file));
            }
        }
        if let Some(ref udd) = default_user_data_dir {
            for (k, v) in load_avatars_batch(udd, standard_targets) {
                out.insert(k, v);
            }
        }
        out
    })
    .await
    .map_err(|e| format!("Gagal memuat avatar: {e}"))
}

#[tauri::command]
fn get_open_chrome_profiles(store: State<Arc<StoreState>>) -> OpenProfilesSnapshot {
    let (udd_override, custom_pairs) = {
        let Ok(state) = store.data.lock() else {
            return OpenProfilesSnapshot {
                standard: Vec::new(),
                custom: Vec::new(),
            };
        };
        let customs: Vec<(String, String)> = state
            .custom_profiles
            .iter()
            .map(|c| (c.id.clone(), c.user_data_dir.clone()))
            .collect();
        (state.settings.user_data_dir_override.clone(), customs)
    };

    let Ok(real_udd) = resolve_user_data_dir(&udd_override) else {
        return OpenProfilesSnapshot {
            standard: Vec::new(),
            custom: Vec::new(),
        };
    };

    let mut std_dirs = Vec::new();
    if let Ok(entries) = fs::read_dir(&real_udd) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() && path.join("Preferences").is_file() {
                if let Some(name) = entry.file_name().to_str() {
                    std_dirs.push(name.to_string());
                }
            }
        }
    }
    if !std_dirs.iter().any(|d| d.eq_ignore_ascii_case("Default")) && real_udd.join("Default").is_dir()
    {
        std_dirs.push("Default".to_string());
    }

    let (standard, custom) = find_open_chrome_profiles(&real_udd, &std_dirs, &custom_pairs);
    OpenProfilesSnapshot { standard, custom }
}

#[tauri::command]
fn launch_chrome_profile(
    store: State<Arc<StoreState>>,
    relay: State<Arc<ProxyRelayManager>>,
    directory: String,
    incognito: bool,
    url_override: Option<String>,
) -> Result<LaunchProfileResult, String> {
    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;

    let chrome_exe = resolve_chrome_exe(&state.settings.chrome_exe_override)?;
    let user_data_override = state.settings.user_data_dir_override.clone();
    let pool_snapshot = state.proxy_config.pool.clone();
    let custom_udds: Vec<String> = state
        .custom_profiles
        .iter()
        .map(|c| c.user_data_dir.clone())
        .collect();

    let (base_args, proxy_enabled, proxy_raw, startup_url) = {
        let meta = state.profiles.entry(directory.clone()).or_default();
        (
            meta.extra_args.clone(),
            meta.proxy_enabled,
            meta.proxy_raw.clone(),
            meta.startup_url.clone(),
        )
    };

    let profile_key = format!("standard::{directory}");
    let real_udd = resolve_user_data_dir(&user_data_override)?;
    let proxy_conflicts = if proxy_enabled {
        detect_conflicting_proxy_extensions(&real_udd, &directory)
    } else {
        Vec::new()
    };

    if proxy_enabled {
        if is_profile_loaded_in_chrome(&real_udd, &directory)
            && !relay.is_profile_attached(&profile_key)
        {
            return Err(format!(
                "PROFILE_LOCKED_IN_CHROME::Profil '{directory}' masih aktif di memori/background Chrome tanpa proxy sehingga Chrome mengabaikan setting proxy baru."
            ));
        }
        let has_url_override = url_override
            .as_deref()
            .map(|u| !u.trim().is_empty())
            .unwrap_or(false);
        if !incognito
            && !has_url_override
            && focus_existing_standard_profile(&real_udd, &directory, &custom_udds)
        {
            return Ok(LaunchProfileResult {
                action: "focused".to_string(),
                proxy_conflicts,
            });
        }
        let port = resolve_profile_relay_port(
            &relay,
            &profile_key,
            true,
            &proxy_raw,
            &pool_snapshot,
        )?
        .ok_or_else(|| "Gagal memulai relay proxy lokal".to_string())?;
        set_profile_preferences_proxy(&real_udd, &directory, port)?;
        relay.mark_profile_attached(&profile_key);
    } else {
        let has_url_override = url_override
            .as_deref()
            .map(|u| !u.trim().is_empty())
            .unwrap_or(false);
        if !incognito
            && !has_url_override
            && focus_existing_standard_profile(&real_udd, &directory, &custom_udds)
        {
            return Ok(LaunchProfileResult {
                action: "focused".to_string(),
                proxy_conflicts,
            });
        }
        let _ = clear_profile_preferences_proxy(&real_udd, &directory);
        relay.set_profile_relay_direct_if_running(&profile_key);
    }

    let url = url_override
        .filter(|u| !u.trim().is_empty())
        .unwrap_or(startup_url);

    spawn_standard_profile(
        &chrome_exe,
        &user_data_override,
        &directory,
        incognito,
        &base_args,
        &url,
    )?;

    let meta = state.profiles.entry(directory).or_default();
    meta.last_launched = now_unix_secs();
    meta.launch_count = meta.launch_count.saturating_add(1);
    store.save_locked(&state)?;
    Ok(LaunchProfileResult {
        action: "launched".to_string(),
        proxy_conflicts,
    })
}

#[tauri::command]
async fn restart_chrome_and_launch_profile(
    store: State<'_, Arc<StoreState>>,
    relay: State<'_, Arc<ProxyRelayManager>>,
    directory: String,
    incognito: bool,
    url_override: Option<String>,
) -> Result<LaunchProfileResult, String> {
    let (chrome_exe, user_data_override, real_udd, pool_snapshot, base_args, proxy_enabled, proxy_raw, startup_url) = {
        let mut state = store
            .data
            .lock()
            .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
        let chrome_exe = resolve_chrome_exe(&state.settings.chrome_exe_override)?;
        let user_data_override = state.settings.user_data_dir_override.clone();
        let real_udd = resolve_user_data_dir(&user_data_override)?;
        let pool_snapshot = state.proxy_config.pool.clone();
        let meta = state.profiles.entry(directory.clone()).or_default();
        (
            chrome_exe,
            user_data_override,
            real_udd,
            pool_snapshot,
            meta.extra_args.clone(),
            meta.proxy_enabled,
            meta.proxy_raw.clone(),
            meta.startup_url.clone(),
        )
    };

    let udd_clone = real_udd.clone();
    let dir_clone = directory.clone();
    tauri::async_runtime::spawn_blocking(move || {
        close_chrome_until_profile_unlocked(&udd_clone, &dir_clone)
    })
    .await
    .map_err(|e| format!("Gagal menutup background Chrome: {e}"))??;

    relay.clear_attached_standard_profiles();

    let profile_key = format!("standard::{directory}");
    let proxy_conflicts = if proxy_enabled {
        detect_conflicting_proxy_extensions(&real_udd, &directory)
    } else {
        Vec::new()
    };

    if proxy_enabled {
        let port = resolve_profile_relay_port(
            &relay,
            &profile_key,
            true,
            &proxy_raw,
            &pool_snapshot,
        )?
        .ok_or_else(|| "Gagal memulai relay proxy lokal".to_string())?;
        set_profile_preferences_proxy(&real_udd, &directory, port)?;
        relay.mark_profile_attached(&profile_key);
    } else {
        let _ = clear_profile_preferences_proxy(&real_udd, &directory);
        relay.set_profile_relay_direct_if_running(&profile_key);
    }

    let url = url_override
        .filter(|u| !u.trim().is_empty())
        .unwrap_or(startup_url);

    spawn_standard_profile(
        &chrome_exe,
        &user_data_override,
        &directory,
        incognito,
        &base_args,
        &url,
    )?;

    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
    let meta = state.profiles.entry(directory).or_default();
    meta.last_launched = now_unix_secs();
    meta.launch_count = meta.launch_count.saturating_add(1);
    store.save_locked(&state)?;
    Ok(LaunchProfileResult {
        action: "launched".to_string(),
        proxy_conflicts,
    })
}

#[tauri::command]
fn launch_custom_profile(
    store: State<Arc<StoreState>>,
    relay: State<Arc<ProxyRelayManager>>,
    id: String,
    incognito: bool,
    url_override: Option<String>,
) -> Result<LaunchProfileResult, String> {
    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;

    let chrome_exe = resolve_chrome_exe(&state.settings.chrome_exe_override)?;
    let pool_snapshot = state.proxy_config.pool.clone();

    let (user_data_dir, base_args, proxy_enabled, proxy_raw, startup_url) = {
        let entry = state
            .custom_profiles
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| "Profil custom tidak ditemukan".to_string())?;
        (
            entry.user_data_dir.clone(),
            entry.extra_args.clone(),
            entry.proxy_enabled,
            entry.proxy_raw.clone(),
            entry.startup_url.clone(),
        )
    };

    let proxy_conflicts = if proxy_enabled {
        detect_conflicting_proxy_extensions(Path::new(&user_data_dir), "Default")
    } else {
        Vec::new()
    };

    let has_url_override = url_override
        .as_deref()
        .map(|u| !u.trim().is_empty())
        .unwrap_or(false);
    if !incognito && !has_url_override && focus_existing_custom_profile(&user_data_dir) {
        return Ok(LaunchProfileResult {
            action: "focused".to_string(),
            proxy_conflicts,
        });
    }

    let proxy_key = format!("custom::{id}");
    let proxy_arg = resolve_profile_proxy_arg(
        &relay,
        &proxy_key,
        proxy_enabled,
        &proxy_raw,
        &pool_snapshot,
    )?;
    let combined_args = combine_extra_args(&base_args, proxy_arg.as_deref());
    let url = url_override
        .filter(|u| !u.trim().is_empty())
        .unwrap_or(startup_url);

    spawn_custom_profile(
        &chrome_exe,
        &user_data_dir,
        incognito,
        &combined_args,
        &url,
    )?;

    if let Some(entry) = state.custom_profiles.iter_mut().find(|p| p.id == id) {
        entry.last_launched = now_unix_secs();
        entry.launch_count = entry.launch_count.saturating_add(1);
    }
    store.save_locked(&state)?;
    Ok(LaunchProfileResult {
        action: "launched".to_string(),
        proxy_conflicts,
    })
}

#[tauri::command]
fn launch_group_profiles(
    store: State<Arc<StoreState>>,
    relay: State<Arc<ProxyRelayManager>>,
    group: String,
) -> Result<usize, String> {
    let target_group = group.trim().to_string();
    if target_group.is_empty() {
        return Err("Nama grup tidak boleh kosong".to_string());
    }

    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;

    let chrome_exe = resolve_chrome_exe(&state.settings.chrome_exe_override)?;
    let user_data_override = state.settings.user_data_dir_override.clone();
    let user_data_dir = resolve_user_data_dir(&user_data_override)?;
    let pool_snapshot = state.proxy_config.pool.clone();
    let existing: HashMap<String, RawChromeProfile> = read_chrome_profiles(&user_data_dir)
        .unwrap_or_default()
        .into_iter()
        .map(|p| (p.directory.clone(), p))
        .collect();

    let mut standard_jobs: Vec<(String, String, String, String)> = Vec::new();
    let now = now_unix_secs();

    for (dir, meta) in state.profiles.iter_mut() {
        if meta.group.eq_ignore_ascii_case(&target_group) && existing.contains_key(dir) {
            let proxy_key = format!("standard::{dir}");
            if meta.proxy_enabled {
                let port = resolve_profile_relay_port(
                    &relay,
                    &proxy_key,
                    true,
                    &meta.proxy_raw,
                    &pool_snapshot,
                )?
                .ok_or_else(|| "Gagal memulai relay proxy lokal".to_string())?;
                set_profile_preferences_proxy(&user_data_dir, dir, port)?;
                relay.mark_profile_attached(&proxy_key);
            } else {
                let _ = clear_profile_preferences_proxy(&user_data_dir, dir);
                relay.set_profile_relay_direct_if_running(&proxy_key);
            }
            standard_jobs.push((
                user_data_override.clone(),
                dir.clone(),
                meta.extra_args.clone(),
                meta.startup_url.clone(),
            ));
            meta.last_launched = now;
            meta.launch_count = meta.launch_count.saturating_add(1);
        }
    }

    let mut custom_jobs: Vec<(String, String, String)> = Vec::new();
    for cp in state.custom_profiles.iter_mut() {
        if cp.group.eq_ignore_ascii_case(&target_group) {
            let proxy_key = format!("custom::{}", cp.id);
            let proxy_arg = resolve_profile_proxy_arg(
                &relay,
                &proxy_key,
                cp.proxy_enabled,
                &cp.proxy_raw,
                &pool_snapshot,
            )?;
            let combined_args = combine_extra_args(&cp.extra_args, proxy_arg.as_deref());
            custom_jobs.push((
                cp.user_data_dir.clone(),
                combined_args,
                cp.startup_url.clone(),
            ));
            cp.last_launched = now;
            cp.launch_count = cp.launch_count.saturating_add(1);
        }
    }

    let total = standard_jobs.len() + custom_jobs.len();
    if total == 0 {
        return Err(format!("Belum ada profil di grup '{target_group}'"));
    }

    store.save_locked(&state)?;

    thread::spawn(move || {
        for (eff_udd, dir, extra_args, url) in standard_jobs {
            let _ = spawn_standard_profile(
                &chrome_exe,
                &eff_udd,
                &dir,
                false,
                &extra_args,
                &url,
            );
            thread::sleep(Duration::from_millis(250));
        }
        for (udd, extra_args, url) in custom_jobs {
            let _ = spawn_custom_profile(&chrome_exe, &udd, false, &extra_args, &url);
            thread::sleep(Duration::from_millis(250));
        }
    });

    Ok(total)
}

#[tauri::command]
fn start_ag_scan(
    store: State<Arc<StoreState>>,
    scanner: State<Arc<ScannerState>>,
    targets: Vec<ScanTarget>,
    concurrency: Option<usize>,
    auto_appeal: Option<bool>,
) -> Result<ScanQueueSnapshot, String> {
    let (default_threads, default_appeal) = store
        .data
        .lock()
        .map(|s| (s.settings.scan_threads, s.settings.auto_submit_appeal))
        .unwrap_or((3, true));
    let threads = concurrency.unwrap_or(default_threads);
    let appeal = auto_appeal.unwrap_or(default_appeal);
    scanner.start_scan(targets, threads, appeal)
}

#[tauri::command]
fn stop_ag_scan(scanner: State<Arc<ScannerState>>) -> ScanQueueSnapshot {
    scanner.stop_scan()
}

#[tauri::command]
fn get_scanner_status(scanner: State<Arc<ScannerState>>) -> ScanQueueSnapshot {
    scanner.snapshot()
}

#[tauri::command]
fn resolve_scan_job_manual(
    scanner: State<Arc<ScannerState>>,
    job_id: String,
    status: String,
) -> ScanQueueSnapshot {
    scanner.resolve_job(Some(&job_id), None, None, &status, false, "manual");
    scanner.snapshot()
}

#[tauri::command]
fn set_ag_status_manual(
    scanner: State<Arc<ScannerState>>,
    directory: String,
    email: String,
    status: String,
) -> Result<(), String> {
    scanner.set_manual_status(&directory, &email, &status)
}

#[tauri::command]
fn open_appeal_page(
    store: State<Arc<StoreState>>,
    directory: String,
    email: String,
    authuser: Option<u32>,
) -> Result<(), String> {
    let state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
    let chrome_exe = resolve_chrome_exe(&state.settings.chrome_exe_override)?;
    let url = build_appeal_url(authuser, &email, None, false);
    spawn_standard_profile(
        &chrome_exe,
        &state.settings.user_data_dir_override,
        &directory,
        false,
        "",
        &url,
    )
}

#[tauri::command]
fn open_chrome_extensions_page(
    store: State<Arc<StoreState>>,
    directory: String,
) -> Result<(), String> {
    let state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
    let chrome_exe = resolve_chrome_exe(&state.settings.chrome_exe_override)?;
    spawn_standard_profile(
        &chrome_exe,
        &state.settings.user_data_dir_override,
        &directory,
        false,
        "",
        "chrome://extensions",
    )
}

#[tauri::command]
fn open_extension_folder() -> Result<(), String> {
    let dir = resolve_extension_dir();
    open_in_explorer(&dir)
}

#[tauri::command]
fn split_account_to_new_profile(
    store: State<Arc<StoreState>>,
    email: String,
) -> Result<String, String> {
    let state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
    let chrome_exe = resolve_chrome_exe(&state.settings.chrome_exe_override)?;
    let user_data_dir = resolve_user_data_dir(&state.settings.user_data_dir_override)?;
    let target_dir = next_profile_directory_name(&user_data_dir, None);

    let login_url = if email.trim().is_empty() {
        "https://accounts.google.com/".to_string()
    } else {
        format!(
            "https://accounts.google.com/AccountChooser?Email={}&continue=https://antigravity.google.com/appeal",
            percent_encode_query(email.trim())
        )
    };

    spawn_standard_profile(
        &chrome_exe,
        &state.settings.user_data_dir_override,
        &target_dir,
        false,
        "",
        &login_url,
    )?;
    Ok(target_dir)
}

#[tauri::command]
fn update_profile_meta(
    store: State<Arc<StoreState>>,
    relay: State<Arc<ProxyRelayManager>>,
    directory: String,
    update: ProfileMetaUpdate,
) -> Result<(), String> {
    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;

    let clean_group = update.group.trim().to_string();
    if !clean_group.is_empty()
        && !state
            .groups
            .iter()
            .any(|g| g.eq_ignore_ascii_case(&clean_group))
    {
        state.groups.push(clean_group.clone());
    }

    let clean_proxy = update.proxy_raw.trim().to_string();
    let parsed_opt = if update.proxy_enabled && !clean_proxy.is_empty() {
        Some(parse_proxy_line(&clean_proxy)?)
    } else {
        None
    };

    let meta = state.profiles.entry(directory.clone()).or_default();
    meta.pinned = update.pinned;
    meta.alias = update.alias.trim().to_string();
    meta.group = clean_group;
    meta.note = update.note.trim().to_string();
    meta.startup_url = update.startup_url.trim().to_string();
    meta.extra_args = update.extra_args.trim().to_string();
    meta.plan_override = update.plan_override.trim().to_string();
    meta.proxy_enabled = update.proxy_enabled;
    meta.proxy_raw = clean_proxy;

    if !update.account_email.trim().is_empty() {
        if let Some(plan_val) = update.account_plan_override {
            let key = store::ag_status_key(&directory, &update.account_email);
            let trimmed = plan_val.trim();
            if trimmed.is_empty() {
                state.account_plans.remove(&key);
            } else {
                state.account_plans.insert(key, trimmed.to_string());
            }
        }
    }

    let udd_override = state.settings.user_data_dir_override.clone();
    store.save_locked(&state)?;
    drop(state);

    let profile_key = format!("standard::{directory}");
    if let Some(parsed) = parsed_opt {
        relay.update_profile_relay_if_running(&profile_key, &parsed);
    } else if !update.proxy_enabled {
        if let Ok(udd) = resolve_user_data_dir(&udd_override) {
            let _ = clear_profile_preferences_proxy(&udd, &directory);
        }
        relay.set_profile_relay_direct_if_running(&profile_key);
    }
    Ok(())
}

#[tauri::command]
fn toggle_pin_profile(store: State<Arc<StoreState>>, directory: String) -> Result<bool, String> {
    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
    let meta = state.profiles.entry(directory).or_default();
    meta.pinned = !meta.pinned;
    let pinned = meta.pinned;
    store.save_locked(&state)?;
    Ok(pinned)
}

#[tauri::command]
fn create_group(store: State<Arc<StoreState>>, name: String) -> Result<Vec<String>, String> {
    let clean = name.trim().to_string();
    if clean.is_empty() {
        return Err("Nama grup tidak boleh kosong".to_string());
    }
    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
    if !state.groups.iter().any(|g| g.eq_ignore_ascii_case(&clean)) {
        state.groups.push(clean);
        store.save_locked(&state)?;
    }
    Ok(state.groups.clone())
}

#[tauri::command]
fn delete_group(store: State<Arc<StoreState>>, name: String) -> Result<Vec<String>, String> {
    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
    state.groups.retain(|g| !g.eq_ignore_ascii_case(&name));
    for meta in state.profiles.values_mut() {
        if meta.group.eq_ignore_ascii_case(&name) {
            meta.group.clear();
        }
    }
    for cp in state.custom_profiles.iter_mut() {
        if cp.group.eq_ignore_ascii_case(&name) {
            cp.group.clear();
        }
    }
    store.save_locked(&state)?;
    Ok(state.groups.clone())
}

#[tauri::command]
fn save_custom_profile(
    store: State<Arc<StoreState>>,
    relay: State<Arc<ProxyRelayManager>>,
    mut profile: CustomProfile,
) -> Result<Vec<CustomProfile>, String> {
    profile.name = profile.name.trim().to_string();
    profile.user_data_dir = profile.user_data_dir.trim().to_string();
    profile.group = profile.group.trim().to_string();
    profile.note = profile.note.trim().to_string();
    profile.startup_url = profile.startup_url.trim().to_string();
    profile.extra_args = profile.extra_args.trim().to_string();
    profile.proxy_raw = profile.proxy_raw.trim().to_string();
    profile.plan_override = profile.plan_override.trim().to_string();
    let parsed_opt = if profile.proxy_enabled && !profile.proxy_raw.is_empty() {
        Some(parse_proxy_line(&profile.proxy_raw)?)
    } else {
        None
    };

    if profile.name.is_empty() || profile.user_data_dir.is_empty() {
        return Err("Nama dan folder User Data wajib diisi".to_string());
    }

    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;

    if !profile.group.is_empty()
        && !state
            .groups
            .iter()
            .any(|g| g.eq_ignore_ascii_case(&profile.group))
    {
        state.groups.push(profile.group.clone());
    }

    let target_id = if profile.id.trim().is_empty() {
        profile.id = format!("custom-{}", now_unix_secs());
        profile.id.clone()
    } else {
        profile.id.clone()
    };
    let proxy_enabled = profile.proxy_enabled;
    if let Some(existing) = state.custom_profiles.iter_mut().find(|p| p.id == target_id) {
        profile.last_launched = existing.last_launched;
        profile.launch_count = existing.launch_count;
        *existing = profile;
    } else {
        state.custom_profiles.push(profile);
    }

    store.save_locked(&state)?;
    let profile_key = format!("custom::{target_id}");
    if let Some(parsed) = parsed_opt {
        relay.update_profile_relay_if_running(&profile_key, &parsed);
    } else if !proxy_enabled {
        relay.set_profile_relay_direct_if_running(&profile_key);
    }
    Ok(state.custom_profiles.clone())
}

#[tauri::command]
fn delete_custom_profile(
    store: State<Arc<StoreState>>,
    id: String,
    delete_folder: Option<bool>,
) -> Result<Vec<CustomProfile>, String> {
    let managed_root = store.proxy_profiles_root();
    let mut dir_to_remove: Option<PathBuf> = None;

    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;

    if delete_folder.unwrap_or(false) {
        if let Some(target) = state.custom_profiles.iter().find(|p| p.id == id) {
            let p = PathBuf::from(&target.user_data_dir);
            if p.exists() {
                if let (Ok(canon_root), Ok(canon_dir)) =
                    (fs::canonicalize(&managed_root), fs::canonicalize(&p))
                {
                    if canon_dir.starts_with(&canon_root) && canon_dir != canon_root {
                        dir_to_remove = Some(canon_dir);
                    }
                }
            }
        }
    }

    state.custom_profiles.retain(|p| p.id != id);
    let prefix = format!("{id}::");
    state.ag_statuses.retain(|k, _| !k.starts_with(&prefix));
    state.account_credentials.retain(|k, _| !k.starts_with(&prefix));
    state.forwarders.retain(|k, _| !k.starts_with(&prefix));
    store.save_locked(&state)?;
    let remaining = state.custom_profiles.clone();
    drop(state);

    if let Some(dir) = dir_to_remove {
        let _ = fs::remove_dir_all(dir);
    }

    Ok(remaining)
}

pub(crate) async fn acquire_proxy_from_settings(store: Arc<StoreState>) -> Result<String, String> {
    let cfg = {
        let state = store
            .data
            .lock()
            .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
        state.proxy_config.clone()
    };

    if cfg.source == "flashproxy_api" {
        let api_key = cfg.flashproxy_api_key.trim().to_string();
        let plan_id = cfg.flashproxy_plan_id.trim().to_string();
        if api_key.is_empty() || plan_id.is_empty() {
            return Err("PROXY_API_NOT_CONFIGURED".to_string());
        }

        let country = cfg.flashproxy_country.clone();
        let session = cfg.flashproxy_session.clone();
        let sticky_minutes = cfg.flashproxy_sticky_minutes;
        let protocol = cfg.flashproxy_protocol.clone();
        let format = if protocol.eq_ignore_ascii_case("socks5") {
            "url".to_string()
        } else {
            "hostport".to_string()
        };

        enum ApiPick {
            Single(String),
            FixedList(Vec<String>),
        }

        let picked = tauri::async_runtime::spawn_blocking(move || {
            match flashproxy_generate_proxies(
                &api_key,
                &plan_id,
                1,
                &country,
                &session,
                sticky_minutes,
                &protocol,
                &format,
            ) {
                Ok(mut list) if !list.is_empty() => Ok(ApiPick::Single(list.remove(0))),
                Ok(_) => Err("FlashProxy API tidak mengembalikan proxy".to_string()),
                Err(gen_err) => match flashproxy_get_fixed_ips(&api_key, &plan_id, &protocol, 50) {
                    Ok(ips) if !ips.is_empty() => Ok(ApiPick::FixedList(ips)),
                    _ => Err(gen_err),
                },
            }
        })
        .await
        .map_err(|e| format!("Gagal generate proxy dari FlashProxy API: {e}"))??;

        return match picked {
            ApiPick::Single(line) => Ok(line),
            ApiPick::FixedList(ips) => {
                let mut state = store
                    .data
                    .lock()
                    .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
                let idx = state.proxy_config.next_index % ips.len();
                state.proxy_config.next_index = (idx + 1) % ips.len();
                let _ = store.save_locked(&state);
                Ok(ips[idx].clone())
            }
        };
    }

    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
    let next = pick_next_pool_proxy(&mut state.proxy_config)
        .ok_or_else(|| "PROXY_POOL_EMPTY".to_string())?;
    store.save_locked(&state)?;
    Ok(next)
}

pub(crate) fn extract_email_from_parsed(parsed: &ParsedAccountInput) -> Option<&str> {
    match parsed {
        ParsedAccountInput::AutoLogin(creds) => Some(creds.email.as_str()),
        ParsedAccountInput::EmailOnly(email) => Some(email.as_str()),
        ParsedAccountInput::Empty => None,
    }
}

pub(crate) fn collect_existing_profile_emails(
    store: &StoreState,
    user_data_override: &str,
) -> HashMap<String, String> {
    let mut map: HashMap<String, String> = HashMap::new();
    let (std_meta, custom_list) = match store.data.lock() {
        Ok(s) => (s.profiles.clone(), s.custom_profiles.clone()),
        Err(_) => return map,
    };

    if let Ok(udd) = resolve_user_data_dir(user_data_override) {
        if let Ok(raw_profiles) = read_chrome_profiles(&udd) {
            for raw in raw_profiles {
                let label = std_meta
                    .get(&raw.directory)
                    .map(|m| m.alias.trim())
                    .filter(|a| !a.is_empty())
                    .map(|a| format!("{a} ({})", raw.directory))
                    .unwrap_or_else(|| raw.directory.clone());

                // Only skip emails that are ACTUALLY signed into Chrome (logged_in or paused),
                // NOT empty/logged_out folders left behind by previous QR/failed attempts.
                if raw.auth_status != "logged_out" {
                    let primary = raw.email.trim().to_lowercase();
                    if !primary.is_empty() && primary.contains('@') {
                        map.entry(primary).or_insert_with(|| label.clone());
                    }
                }
                for acc in raw.accounts {
                    if acc.status != "logged_out" {
                        let em = acc.email.trim().to_lowercase();
                        if !em.is_empty() && em.contains('@') {
                            map.entry(em).or_insert_with(|| label.clone());
                        }
                    }
                }
            }
        }
    }

    for cp in &custom_list {
        let label = format!("{} (Custom)", cp.name.trim());
        if let Some(raw) = read_custom_user_data_primary_profile(Path::new(cp.user_data_dir.trim()))
        {
            if raw.auth_status != "logged_out" {
                let primary = raw.email.trim().to_lowercase();
                if !primary.is_empty() && primary.contains('@') {
                    map.entry(primary).or_insert_with(|| label.clone());
                }
            }
            for acc in raw.accounts {
                if acc.status != "logged_out" {
                    let em = acc.email.trim().to_lowercase();
                    if !em.is_empty() && em.contains('@') {
                        map.entry(em).or_insert_with(|| label.clone());
                    }
                }
            }
        }
    }

    map
}

pub(crate) fn find_reusable_empty_standard_profile(
    store: &StoreState,
    user_data_override: &str,
    email: &str,
) -> Option<String> {
    let target_lc = email.trim().to_lowercase();
    if target_lc.is_empty() || !target_lc.contains('@') {
        return None;
    }
    let std_meta = store.data.lock().ok()?.profiles.clone();
    let udd = resolve_user_data_dir(user_data_override).ok()?;
    let raw_by_dir: HashMap<String, RawChromeProfile> = read_chrome_profiles(&udd)
        .unwrap_or_default()
        .into_iter()
        .map(|r| (r.directory.clone(), r))
        .collect();

    let mut matches: Vec<String> = std_meta
        .iter()
        .filter(|(dir, meta)| {
            meta.alias.trim().eq_ignore_ascii_case(&target_lc) && udd.join(dir).is_dir()
        })
        .filter(|(dir, _)| match raw_by_dir.get(dir.as_str()) {
            Some(raw) => {
                raw.auth_status == "logged_out"
                    && !raw.accounts.iter().any(|a| a.status != "logged_out")
            }
            None => true,
        })
        .map(|(dir, _)| dir.clone())
        .collect();
    matches.sort();
    matches.into_iter().next()
}

#[tauri::command]
async fn create_new_chrome_profile(
    store: State<'_, Arc<StoreState>>,
    auto_login: State<'_, Arc<AutoLoginState>>,
    relay: State<'_, Arc<ProxyRelayManager>>,
    folder_name: Option<String>,
    account_input: Option<String>,
    use_proxy: Option<bool>,
    proxy_override: Option<String>,
    create_gmail: Option<bool>,
    skip_if_exists: Option<bool>,
) -> Result<CreateProfileResult, String> {
    let mut folder_opt = folder_name.filter(|s| !s.trim().is_empty());
    let mut account_raw = account_input.unwrap_or_default();
    if account_raw.trim().is_empty() {
        if let Some(ref fname) = folder_opt {
            if looks_like_account_input(fname) {
                account_raw = fname.clone();
                folder_opt = None;
            }
        }
    }

    let parsed = if create_gmail.unwrap_or(false) {
        ParsedAccountInput::Empty
    } else {
        parse_profile_account_input(&account_raw)
    };
    let want_gmail = create_gmail.unwrap_or(false);
    let want_proxy = use_proxy.unwrap_or(false);

    if !want_gmail && skip_if_exists.unwrap_or(true) {
        if let Some(email) = extract_email_from_parsed(&parsed) {
            let user_data_override = store
                .data
                .lock()
                .map(|s| s.settings.user_data_dir_override.clone())
                .unwrap_or_default();
            let existing = collect_existing_profile_emails(&store, &user_data_override);
            if let Some(existing_label) = existing.get(&email.trim().to_lowercase()) {
                return Ok(CreateProfileResult {
                    directory: existing_label.clone(),
                    mode: "skipped_duplicate".to_string(),
                    email: email.to_string(),
                    job_id: None,
                    is_custom: existing_label.contains("(Custom)"),
                    proxy_label: String::new(),
                });
            }
        }
    }

    if want_proxy {
        let proxy_override_clean = proxy_override.unwrap_or_default().trim().to_string();
        let (chrome_exe, user_data_override) = {
            let state = store
                .data
                .lock()
                .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
            (
                resolve_chrome_exe(&state.settings.chrome_exe_override)?,
                state.settings.user_data_dir_override.clone(),
            )
        };

        let chosen = if !proxy_override_clean.is_empty() {
            proxy_override_clean
        } else {
            acquire_proxy_from_settings(Arc::clone(&store)).await?
        };
        let parsed_proxy = parse_proxy_line(&chosen)?;
        let proxy_label = parsed_proxy.masked_label();

        let custom_entry = {
            let mut state = store
                .data
                .lock()
                .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;

            let fallback_prefix = if want_gmail { "gmail" } else { "profile-proxy" };
            let preferred_slug = folder_opt.as_deref().or(match &parsed {
                ParsedAccountInput::EmailOnly(em) => Some(em.as_str()),
                ParsedAccountInput::AutoLogin(creds) => Some(creds.email.as_str()),
                ParsedAccountInput::Empty => None,
            });
            let proxy_root = store.proxy_profiles_root();
            let profile_dir = next_proxy_profile_dir(&proxy_root, preferred_slug, fallback_prefix);
            fs::create_dir_all(&profile_dir)
                .map_err(|e| format!("Gagal membuat folder profil proxy: {e}"))?;

            let dir_display = profile_dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Proxy Profile")
                .to_string();
            let display_name = folder_opt
                .clone()
                .or(match &parsed {
                    ParsedAccountInput::EmailOnly(em) => Some(em.clone()),
                    ParsedAccountInput::AutoLogin(creds) => Some(creds.email.clone()),
                    ParsedAccountInput::Empty => None,
                })
                .unwrap_or_else(|| {
                    if want_gmail {
                        format!("Gmail ({dir_display})")
                    } else {
                        dir_display.clone()
                    }
                });

            let cp = CustomProfile {
                id: format!("proxy-{}-{}", now_unix_secs(), state.custom_profiles.len() + 1),
                name: display_name,
                user_data_dir: profile_dir.to_string_lossy().to_string(),
                group: if want_gmail { "Gmail Proxy".to_string() } else { String::new() },
                note: String::new(),
                startup_url: String::new(),
                extra_args: String::new(),
                proxy_enabled: true,
                proxy_raw: chosen.clone(),
                plan_override: String::new(),
                pinned: false,
                last_launched: now_unix_secs(),
                launch_count: 1,
            };
            if want_gmail && !state.groups.iter().any(|g| g.eq_ignore_ascii_case("Gmail Proxy")) {
                state.groups.push("Gmail Proxy".to_string());
            }
            state.custom_profiles.push(cp.clone());
            store.save_locked(&state)?;
            cp
        };

        let relay_port =
            relay.ensure_profile_relay(&format!("custom::{}", custom_entry.id), &parsed_proxy)?;
        let proxy_arg = format_relay_proxy_arg(relay_port);

        if want_gmail {
            spawn_custom_profile(
                &chrome_exe,
                &custom_entry.user_data_dir,
                false,
                &proxy_arg,
                GMAIL_SIGNUP_URL,
            )?;
            return Ok(CreateProfileResult {
                directory: custom_entry.name,
                mode: "create_gmail".to_string(),
                email: String::new(),
                job_id: None,
                is_custom: true,
                proxy_label,
            });
        }

        return match parsed {
            ParsedAccountInput::Empty => {
                spawn_custom_profile(
                    &chrome_exe,
                    &custom_entry.user_data_dir,
                    false,
                    &proxy_arg,
                    "",
                )?;
                Ok(CreateProfileResult {
                    directory: custom_entry.name,
                    mode: "blank".to_string(),
                    email: String::new(),
                    job_id: None,
                    is_custom: true,
                    proxy_label,
                })
            }
            ParsedAccountInput::EmailOnly(email) => {
                spawn_custom_profile(
                    &chrome_exe,
                    &custom_entry.user_data_dir,
                    false,
                    &proxy_arg,
                    "",
                )?;
                Ok(CreateProfileResult {
                    directory: custom_entry.name,
                    mode: "email_only".to_string(),
                    email,
                    job_id: None,
                    is_custom: true,
                    proxy_label,
                })
            }
            ParsedAccountInput::AutoLogin(creds) => {
                let email = creds.email.clone();
                if let Ok(mut state) = store.data.lock() {
                    let key = ag_status_key(&custom_entry.id, &email);
                    state.account_credentials.insert(
                        key,
                        AccountCredential {
                            email: creds.email.clone(),
                            password: creds.password.clone(),
                            totp_secret: creds.totp_secret.clone(),
                            updated_at: now_unix_secs(),
                        },
                    );
                    let _ = store.save_locked(&state);
                }
                let snap = auto_login.start_job(
                    chrome_exe,
                    user_data_override,
                    custom_entry.user_data_dir,
                    creds,
                    true,
                    proxy_arg,
                )?;
                Ok(CreateProfileResult {
                    directory: custom_entry.name,
                    mode: "auto_login".to_string(),
                    email,
                    job_id: Some(snap.job_id),
                    is_custom: true,
                    proxy_label,
                })
            }
        };
    }

    let reusable_dir = if folder_opt.is_none() {
        if let Some(email) = extract_email_from_parsed(&parsed) {
            let udd_override = store
                .data
                .lock()
                .map(|s| s.settings.user_data_dir_override.clone())
                .unwrap_or_default();
            find_reusable_empty_standard_profile(&store, &udd_override, email)
        } else {
            None
        }
    } else {
        None
    };

    let (chrome_exe, user_data_override, target_dir) = {
        let mut state = store
            .data
            .lock()
            .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
        let chrome_exe = resolve_chrome_exe(&state.settings.chrome_exe_override)?;
        let user_data_dir = resolve_user_data_dir(&state.settings.user_data_dir_override)?;
        let target_dir = reusable_dir
            .clone()
            .unwrap_or_else(|| next_profile_directory_name(&user_data_dir, folder_opt.as_deref()));

        if reusable_dir.is_some() {
            let meta = state.profiles.entry(target_dir.clone()).or_default();
            if matches!(meta.group.as_str(), "Perlu Verif QR" | "Login Gagal") {
                meta.group.clear();
            }
            if meta.note.starts_with("Perlu Verif QR") || meta.note.starts_with("Perlu verif QR") {
                meta.note.clear();
            }
        }

        match &parsed {
            ParsedAccountInput::EmailOnly(email) => {
                let meta = state.profiles.entry(target_dir.clone()).or_default();
                if meta.alias.trim().is_empty() {
                    meta.alias = email.clone();
                }
                store.save_locked(&state)?;
            }
            ParsedAccountInput::AutoLogin(creds) => {
                let meta = state.profiles.entry(target_dir.clone()).or_default();
                if meta.alias.trim().is_empty() {
                    meta.alias = creds.email.clone();
                }
                let cred_key = ag_status_key(&target_dir, &creds.email);
                state.account_credentials.insert(
                    cred_key,
                    AccountCredential {
                        email: creds.email.clone(),
                        password: creds.password.clone(),
                        totp_secret: creds.totp_secret.clone(),
                        updated_at: now_unix_secs(),
                    },
                );
                store.save_locked(&state)?;
            }
            ParsedAccountInput::Empty => {
                if want_gmail {
                    let meta = state.profiles.entry(target_dir.clone()).or_default();
                    if meta.alias.trim().is_empty() {
                        meta.alias = format!("Create Gmail ({target_dir})");
                    }
                    store.save_locked(&state)?;
                }
            }
        }

        (
            chrome_exe,
            state.settings.user_data_dir_override.clone(),
            target_dir,
        )
    };

    if want_gmail {
        spawn_standard_profile(
            &chrome_exe,
            &user_data_override,
            &target_dir,
            false,
            "",
            GMAIL_SIGNUP_URL,
        )?;
        return Ok(CreateProfileResult {
            directory: target_dir,
            mode: "create_gmail".to_string(),
            email: String::new(),
            job_id: None,
            is_custom: false,
            proxy_label: String::new(),
        });
    }

    match parsed {
        ParsedAccountInput::Empty => {
            spawn_standard_profile(
                &chrome_exe,
                &user_data_override,
                &target_dir,
                false,
                "",
                "",
            )?;
            Ok(CreateProfileResult {
                directory: target_dir,
                mode: "blank".to_string(),
                email: String::new(),
                job_id: None,
                is_custom: false,
                proxy_label: String::new(),
            })
        }
        ParsedAccountInput::EmailOnly(email) => {
            spawn_standard_profile(
                &chrome_exe,
                &user_data_override,
                &target_dir,
                false,
                "",
                "",
            )?;
            Ok(CreateProfileResult {
                directory: target_dir,
                mode: "email_only".to_string(),
                email,
                job_id: None,
                is_custom: false,
                proxy_label: String::new(),
            })
        }
        ParsedAccountInput::AutoLogin(creds) => {
            let email = creds.email.clone();
            let snap = auto_login.start_job(
                chrome_exe,
                user_data_override,
                target_dir.clone(),
                creds,
                false,
                String::new(),
            )?;
            Ok(CreateProfileResult {
                directory: target_dir,
                mode: "auto_login".to_string(),
                email,
                job_id: Some(snap.job_id),
                is_custom: false,
                proxy_label: String::new(),
            })
        }
    }
}

#[tauri::command]
fn get_auto_login_jobs(auto_login: State<Arc<AutoLoginState>>) -> Vec<AutoLoginJobSnapshot> {
    auto_login.snapshot()
}

#[tauri::command]
fn cancel_auto_login_job(
    auto_login: State<Arc<AutoLoginState>>,
    job_id: String,
) -> Vec<AutoLoginJobSnapshot> {
    auto_login.cancel_job(&job_id)
}

#[tauri::command]
fn dismiss_auto_login_job(
    auto_login: State<Arc<AutoLoginState>>,
    job_id: String,
) -> Vec<AutoLoginJobSnapshot> {
    auto_login.dismiss_job(&job_id)
}

#[tauri::command]
fn start_bulk_create_profiles(
    bulk_create: State<Arc<BulkCreateState>>,
    options: BulkCreateOptions,
) -> Result<BulkCreateSnapshot, String> {
    bulk_create.start(options)
}

#[tauri::command]
fn get_bulk_create_status(bulk_create: State<Arc<BulkCreateState>>) -> BulkCreateSnapshot {
    bulk_create.snapshot()
}

#[tauri::command]
fn pause_bulk_create(bulk_create: State<Arc<BulkCreateState>>) -> BulkCreateSnapshot {
    bulk_create.toggle_pause()
}

#[tauri::command]
fn skip_bulk_create_current(bulk_create: State<Arc<BulkCreateState>>) -> BulkCreateSnapshot {
    bulk_create.skip_current()
}

#[tauri::command]
fn stop_bulk_create(bulk_create: State<Arc<BulkCreateState>>) -> BulkCreateSnapshot {
    bulk_create.stop()
}

#[tauri::command]
fn dismiss_bulk_create(bulk_create: State<Arc<BulkCreateState>>) -> BulkCreateSnapshot {
    bulk_create.dismiss()
}

#[tauri::command]
fn save_mail_api_config(
    store: State<Arc<StoreState>>,
    mut config: MailApiConfig,
) -> Result<MailApiConfig, String> {
    config.base_url = normalize_mail_base_url(&config.base_url);
    config.api_key = config.api_key.trim().to_string();
    config.default_target_email = config.default_target_email.trim().to_string();
    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
    state.mail_api_config = config.clone();
    store.save_locked(&state)?;
    Ok(config)
}

#[tauri::command]
fn save_account_credential(
    store: State<Arc<StoreState>>,
    directory: String,
    email: String,
    raw_credential: String,
) -> Result<String, String> {
    let dir = directory.trim();
    if dir.is_empty() {
        return Err("Folder profil tidak valid".to_string());
    }
    let clean_raw = raw_credential.trim();
    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;

    if clean_raw.is_empty() {
        let key = ag_status_key(dir, &email);
        state.account_credentials.remove(&key);
        store.save_locked(&state)?;
        return Ok(String::new());
    }

    match parse_profile_account_input(clean_raw) {
        ParsedAccountInput::AutoLogin(creds) => {
            let eff_email = if !creds.email.trim().is_empty() {
                creds.email.clone()
            } else {
                email.trim().to_string()
            };
            let saved = AccountCredential {
                email: eff_email.clone(),
                password: creds.password,
                totp_secret: creds.totp_secret,
                updated_at: now_unix_secs(),
            };
            let formatted = saved.format_pipe();
            let key = ag_status_key(dir, &eff_email);
            state.account_credentials.insert(key, saved);
            store.save_locked(&state)?;
            Ok(formatted)
        }
        _ => Err("Format kredensial tidak valid. Gunakan: email|password|2fa (atau email|password)".to_string()),
    }
}

#[tauri::command]
async fn mail_list_domains_cmd(
    store: State<'_, Arc<StoreState>>,
    base_url: Option<String>,
) -> Result<Vec<String>, String> {
    let resolved_base = match base_url.filter(|s| !s.trim().is_empty()) {
        Some(b) => normalize_mail_base_url(&b),
        None => {
            let state = store
                .data
                .lock()
                .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
            normalize_mail_base_url(&state.mail_api_config.base_url)
        }
    };
    tauri::async_runtime::spawn_blocking(move || mail_list_domains(&resolved_base))
        .await
        .map_err(|e| format!("Gagal memuat domain mail API: {e}"))?
}

#[tauri::command]
async fn mail_create_inbox_cmd(
    store: State<'_, Arc<StoreState>>,
    username: Option<String>,
    domain: Option<String>,
    make_permanent: bool,
) -> Result<CreatedInbox, String> {
    let (base_url, api_key) = {
        let state = store
            .data
            .lock()
            .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
        (
            normalize_mail_base_url(&state.mail_api_config.base_url),
            state.mail_api_config.api_key.clone(),
        )
    };
    let u = username.unwrap_or_default();
    let d = domain.unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || {
        mail_create_inbox(&base_url, &api_key, &u, &d, make_permanent)
    })
    .await
    .map_err(|e| format!("Gagal membuat inbox baru: {e}"))?
}

#[tauri::command]
async fn mail_check_inbox_cmd(
    store: State<'_, Arc<StoreState>>,
    address: String,
) -> Result<InboxCheckResult, String> {
    let (base_url, api_key) = {
        let state = store
            .data
            .lock()
            .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
        (
            normalize_mail_base_url(&state.mail_api_config.base_url),
            state.mail_api_config.api_key.clone(),
        )
    };
    tauri::async_runtime::spawn_blocking(move || {
        mail_check_inbox_summary(&base_url, &api_key, &address)
    })
    .await
    .map_err(|e| format!("Gagal memeriksa inbox: {e}"))?
}

#[tauri::command]
fn save_forwarder_manual(
    store: State<Arc<StoreState>>,
    directory: String,
    source_email: String,
    target_email: String,
    status: Option<String>,
) -> Result<(), String> {
    let dir = directory.trim();
    let target = target_email.trim();
    if dir.is_empty() {
        return Err("Folder profil tidak valid".to_string());
    }
    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
    let key = ag_status_key(dir, &source_email);
    if target.is_empty() {
        state.forwarders.remove(&key);
    } else {
        let existing = state.forwarders.get(&key).cloned().unwrap_or_default();
        state.forwarders.insert(
            key,
            ForwarderRecord {
                target_email: target.to_string(),
                status: status
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| {
                        if existing.status.is_empty() {
                            "pending_confirm".to_string()
                        } else {
                            existing.status
                        }
                    }),
                updated_at: now_unix_secs(),
                last_otp: existing.last_otp,
                last_link: existing.last_link,
                share_token: existing.share_token,
            },
        );
    }
    store.save_locked(&state)?;
    Ok(())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn start_gmail_forwarder(
    store: State<Arc<StoreState>>,
    relay: State<Arc<ProxyRelayManager>>,
    forwarder: State<Arc<ForwarderState>>,
    kind: String,
    id: String,
    source_email: String,
    authuser: u32,
    target_email: String,
    raw_credential: String,
    save_credential: bool,
    share_token: Option<String>,
) -> Result<ForwarderJobSnapshot, String> {
    let target = target_email.trim().to_string();
    if target.is_empty() || !target.contains('@') {
        return Err("Masukkan alamat email tujuan forward yang valid (contoh: ryandiaz@dropdeck.biz.id)".to_string());
    }
    let is_custom = kind == "custom";
    let clean_raw_cred = raw_credential.trim().to_string();

    let (
        chrome_exe,
        user_data_override,
        real_udd,
        custom_udds,
        custom_user_data_dir,
        extra_args,
        creds,
        mail_base_url,
        mail_api_key,
    ) = {
        let mut state = store
            .data
            .lock()
            .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
        let chrome_exe = resolve_chrome_exe(&state.settings.chrome_exe_override)?;
        let udd_override = state.settings.user_data_dir_override.clone();
        let real_udd = resolve_user_data_dir(&udd_override)?;
        let custom_udds: Vec<String> = state
            .custom_profiles
            .iter()
            .map(|c| c.user_data_dir.clone())
            .collect();
        let pool_snapshot = state.proxy_config.pool.clone();

        let (custom_udd, base_args, proxy_enabled, proxy_raw) = if is_custom {
            let cp = state
                .custom_profiles
                .iter()
                .find(|c| c.id == id)
                .ok_or_else(|| "Profil custom tidak ditemukan".to_string())?;
            (
                cp.user_data_dir.clone(),
                cp.extra_args.clone(),
                cp.proxy_enabled,
                cp.proxy_raw.clone(),
            )
        } else {
            let meta = state.profiles.entry(id.clone()).or_default();
            (
                String::new(),
                meta.extra_args.clone(),
                meta.proxy_enabled,
                meta.proxy_raw.clone(),
            )
        };

        let mut extra_launch_args = base_args.clone();
        if proxy_enabled {
            let profile_key = if is_custom {
                format!("custom::{id}")
            } else {
                format!("standard::{id}")
            };
            if is_custom {
                let proxy_arg = resolve_profile_proxy_arg(
                    &relay,
                    &profile_key,
                    true,
                    &proxy_raw,
                    &pool_snapshot,
                )?;
                extra_launch_args = combine_extra_args(&base_args, proxy_arg.as_deref());
            } else if let Some(port) =
                resolve_profile_relay_port(&relay, &profile_key, true, &proxy_raw, &pool_snapshot)?
            {
                let _ = set_profile_preferences_proxy(&real_udd, &id, port);
                relay.mark_profile_attached(&profile_key);
            }
        }

        let resolved_creds: Option<AutoLoginCredentials> = if !clean_raw_cred.is_empty() {
            match parse_profile_account_input(&clean_raw_cred) {
                ParsedAccountInput::AutoLogin(c) => {
                    if save_credential {
                        let key = ag_status_key(&id, &source_email);
                        state.account_credentials.insert(
                            key,
                            AccountCredential {
                                email: if !c.email.is_empty() {
                                    c.email.clone()
                                } else {
                                    source_email.trim().to_string()
                                },
                                password: c.password.clone(),
                                totp_secret: c.totp_secret.clone(),
                                updated_at: now_unix_secs(),
                            },
                        );
                    }
                    Some(c)
                }
                _ => {
                    return Err("Format kredensial opsional tidak valid. Gunakan: email|password|2fa (atau kosongkan)".to_string());
                }
            }
        } else {
            let key = ag_status_key(&id, &source_email);
            let prof_key = ag_status_key(&id, "");
            let src_lc = source_email.trim().to_lowercase();
            let found = state
                .account_credentials
                .get(&key)
                .or_else(|| state.account_credentials.get(&prof_key))
                .or_else(|| {
                    if src_lc.is_empty() {
                        None
                    } else {
                        state
                            .account_credentials
                            .values()
                            .find(|c| c.email.trim().eq_ignore_ascii_case(&src_lc))
                    }
                });
            found.and_then(|c| {
                if c.password.trim().is_empty() {
                    None
                } else {
                    Some(AutoLoginCredentials {
                        email: c.email.clone(),
                        password: c.password.clone(),
                        totp_secret: c.totp_secret.clone(),
                    })
                }
            })
        };

        let fwd_key = ag_status_key(&id, &source_email);
        let prev_share = state
            .forwarders
            .get(&fwd_key)
            .map(|r| r.share_token.clone())
            .unwrap_or_default();
        let next_share = share_token
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(prev_share);
        state.forwarders.insert(
            fwd_key,
            ForwarderRecord {
                target_email: target.clone(),
                status: "pending_confirm".to_string(),
                updated_at: now_unix_secs(),
                last_otp: String::new(),
                last_link: String::new(),
                share_token: next_share,
            },
        );
        let mail_base = normalize_mail_base_url(&state.mail_api_config.base_url);
        let mail_key = state.mail_api_config.api_key.clone();
        store.save_locked(&state)?;

        (
            chrome_exe,
            udd_override,
            real_udd,
            custom_udds,
            custom_udd,
            extra_launch_args,
            resolved_creds,
            mail_base,
            mail_key,
        )
    };

    forwarder.start_job(ForwarderJobParams {
        chrome_exe,
        user_data_override,
        real_udd,
        custom_udds,
        directory: id,
        is_custom,
        custom_user_data_dir,
        extra_launch_args: extra_args,
        source_email: source_email.trim().to_string(),
        authuser,
        target_email: target,
        creds,
        mail_base_url,
        mail_api_key,
        share_token: String::new(),
    })
}

#[tauri::command]
fn get_forwarder_jobs(forwarder: State<Arc<ForwarderState>>) -> Vec<ForwarderJobSnapshot> {
    forwarder.snapshot()
}

#[tauri::command]
fn cancel_forwarder_job(
    forwarder: State<Arc<ForwarderState>>,
    job_id: String,
) -> Vec<ForwarderJobSnapshot> {
    forwarder.cancel_job(&job_id)
}

#[tauri::command]
fn get_app_logs(logger: State<Arc<AppLogger>>) -> Vec<LogEntry> {
    logger.snapshot()
}

#[tauri::command]
fn clear_app_logs(logger: State<Arc<AppLogger>>) {
    logger.clear();
}

#[tauri::command]
fn dismiss_forwarder_job(
    forwarder: State<Arc<ForwarderState>>,
    job_id: String,
) -> Vec<ForwarderJobSnapshot> {
    forwarder.dismiss_job(&job_id)
}

#[tauri::command]
fn delete_chrome_profile(store: State<Arc<StoreState>>, directory: String) -> Result<(), String> {
    let dir_clean = directory.trim().to_string();
    let user_data_dir = {
        let state = store
            .data
            .lock()
            .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
        resolve_user_data_dir(&state.settings.user_data_dir_override)?
    };

    delete_chrome_profile_on_disk(&user_data_dir, &dir_clean)?;

    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
    state.profiles.remove(&dir_clean);
    let prefix = format!("{dir_clean}::");
    state
        .ag_statuses
        .retain(|k, _| !k.starts_with(&prefix));
    state
        .account_plans
        .retain(|k, _| !k.starts_with(&prefix));
    state
        .account_credentials
        .retain(|k, _| !k.starts_with(&prefix));
    state
        .forwarders
        .retain(|k, _| !k.starts_with(&prefix));
    store.save_locked(&state)?;
    Ok(())
}

#[tauri::command]
fn update_settings(
    store: State<Arc<StoreState>>,
    mut settings: AppSettings,
) -> Result<AppSettings, String> {
    settings.scan_threads = settings.scan_threads.clamp(1, 5);
    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
    state.settings = settings.clone();
    store.save_locked(&state)?;
    Ok(settings)
}

#[tauri::command]
fn open_profile_folder(
    store: State<Arc<StoreState>>,
    target: String,
    is_custom: bool,
) -> Result<(), String> {
    let state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
    let path = if is_custom {
        PathBuf::from(target)
    } else {
        let user_data_dir = resolve_user_data_dir(&state.settings.user_data_dir_override)?;
        user_data_dir.join(target)
    };
    open_in_explorer(&path)
}

#[tauri::command]
async fn check_for_updates() -> Result<updater::UpdateCheckResult, String> {
    tauri::async_runtime::spawn_blocking(updater::check_latest_release)
        .await
        .map_err(|e| format!("Gagal mengecek update: {e}"))?
}

#[tauri::command]
async fn download_and_install_update(
    app: tauri::AppHandle,
    installer_url: String,
    installer_name: String,
) -> Result<(), String> {
    let path = tauri::async_runtime::spawn_blocking(move || {
        updater::download_installer_to_temp(&installer_url, &installer_name)
    })
    .await
    .map_err(|e| format!("Gagal mengunduh update: {e}"))??;

    updater::launch_installer(&path)?;
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(350));
        app.exit(0);
    });
    Ok(())
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    updater::open_external_url(&url)
}

#[tauri::command]
fn save_proxy_config(
    store: State<Arc<StoreState>>,
    mut config: ProxyConfig,
) -> Result<ProxyConfig, String> {
    config.source = if config.source.trim().eq_ignore_ascii_case("flashproxy_api") {
        "flashproxy_api".to_string()
    } else {
        "list".to_string()
    };

    let raw_joined = config.pool.join("\n");
    let parsed_summary = parse_proxy_list(&raw_joined);
    if !parsed_summary.errors.is_empty() {
        let first = &parsed_summary.errors[0];
        return Err(format!(
            "Baris proxy #{} tidak valid ({}): {}",
            first.line_number, first.line, first.error
        ));
    }
    config.pool = parsed_summary.valid_lines;
    if !config.pool.is_empty() {
        config.next_index %= config.pool.len();
    } else {
        config.next_index = 0;
    }
    config.flashproxy_api_key = config.flashproxy_api_key.trim().to_string();
    config.flashproxy_plan_id = config.flashproxy_plan_id.trim().to_string();
    config.flashproxy_country = config.flashproxy_country.trim().to_ascii_uppercase();
    config.flashproxy_sticky_minutes = config.flashproxy_sticky_minutes.clamp(1, 120);

    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
    state.proxy_config = config.clone();
    store.save_locked(&state)?;
    Ok(config)
}

#[tauri::command]
fn toggle_proxy_default(store: State<Arc<StoreState>>) -> Result<ProxyConfig, String> {
    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
    state.proxy_config.default_enabled = !state.proxy_config.default_enabled;
    let updated = state.proxy_config.clone();
    store.save_locked(&state)?;
    Ok(updated)
}

#[tauri::command]
async fn toggle_profile_proxy(
    store: State<'_, Arc<StoreState>>,
    relay: State<'_, Arc<ProxyRelayManager>>,
    kind: String,
    id: String,
) -> Result<bool, String> {
    let (cur_enabled, has_raw, source) = {
        let state = store
            .data
            .lock()
            .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
        let src = state.proxy_config.source.clone();
        if kind == "custom" {
            let entry = state
                .custom_profiles
                .iter()
                .find(|p| p.id == id)
                .ok_or_else(|| "Profil custom tidak ditemukan".to_string())?;
            (entry.proxy_enabled, !entry.proxy_raw.trim().is_empty(), src)
        } else {
            let (en, has) = state
                .profiles
                .get(&id)
                .map(|m| (m.proxy_enabled, !m.proxy_raw.trim().is_empty()))
                .unwrap_or((false, false));
            (en, has, src)
        }
    };

    if cur_enabled {
        let udd_override = {
            let mut state = store
                .data
                .lock()
                .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
            let udd_override = state.settings.user_data_dir_override.clone();
            if kind == "custom" {
                let entry = state
                    .custom_profiles
                    .iter_mut()
                    .find(|p| p.id == id)
                    .ok_or_else(|| "Profil custom tidak ditemukan".to_string())?;
                entry.proxy_enabled = false;
            } else {
                let meta = state.profiles.entry(id.clone()).or_default();
                meta.proxy_enabled = false;
            }
            store.save_locked(&state)?;
            udd_override
        };

        let key = if kind == "custom" {
            format!("custom::{id}")
        } else {
            if let Ok(udd) = resolve_user_data_dir(&udd_override) {
                let _ = clear_profile_preferences_proxy(&udd, &id);
            }
            format!("standard::{id}")
        };
        relay.set_profile_relay_direct_if_running(&key);
        return Ok(false);
    }

    let fresh_proxy = if source == "flashproxy_api" || !has_raw {
        Some(acquire_proxy_from_settings(Arc::clone(&store)).await?)
    } else {
        None
    };

    let active_raw = {
        let mut state = store
            .data
            .lock()
            .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
        let raw_now = if kind == "custom" {
            let entry = state
                .custom_profiles
                .iter_mut()
                .find(|p| p.id == id)
                .ok_or_else(|| "Profil custom tidak ditemukan".to_string())?;
            entry.proxy_enabled = true;
            if let Some(raw) = fresh_proxy {
                entry.proxy_raw = raw;
            }
            entry.proxy_raw.clone()
        } else {
            let meta = state.profiles.entry(id.clone()).or_default();
            meta.proxy_enabled = true;
            if let Some(raw) = fresh_proxy {
                meta.proxy_raw = raw;
            }
            meta.proxy_raw.clone()
        };
        store.save_locked(&state)?;
        raw_now
    };

    if let Ok(parsed) = parse_proxy_line(&active_raw) {
        let key = if kind == "custom" {
            format!("custom::{id}")
        } else {
            format!("standard::{id}")
        };
        relay.update_profile_relay_if_running(&key, &parsed);
    }
    Ok(true)
}

#[tauri::command]
async fn assign_next_proxy_to_profile(
    store: State<'_, Arc<StoreState>>,
    relay: State<'_, Arc<ProxyRelayManager>>,
    kind: String,
    id: String,
) -> Result<String, String> {
    let next_proxy = acquire_proxy_from_settings(Arc::clone(&store)).await?;

    {
        let mut state = store
            .data
            .lock()
            .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;

        if kind == "custom" {
            let entry = state
                .custom_profiles
                .iter_mut()
                .find(|p| p.id == id)
                .ok_or_else(|| "Profil custom tidak ditemukan".to_string())?;
            entry.proxy_enabled = true;
            entry.proxy_raw = next_proxy.clone();
        } else {
            let meta = state.profiles.entry(id.clone()).or_default();
            meta.proxy_enabled = true;
            meta.proxy_raw = next_proxy.clone();
        }

        store.save_locked(&state)?;
    }

    if let Ok(parsed) = parse_proxy_line(&next_proxy) {
        let key = if kind == "custom" {
            format!("custom::{id}")
        } else {
            format!("standard::{id}")
        };
        relay.update_profile_relay_if_running(&key, &parsed);
    }
    Ok(next_proxy)
}

#[tauri::command]
async fn test_proxy(proxy_raw: String) -> Result<ProxyTestResult, String> {
    tauri::async_runtime::spawn_blocking(move || test_proxy_connection(&proxy_raw))
        .await
        .map_err(|e| format!("Gagal mengetes proxy: {e}"))?
}

#[tauri::command]
fn save_otpcepat_config(
    store: State<'_, Arc<StoreState>>,
    config: OtpCepatConfig,
) -> Result<OtpCepatConfig, String> {
    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
    let tier = if config.service_tier.trim().eq_ignore_ascii_case("regular") {
        "regular".to_string()
    } else {
        "promo".to_string()
    };
    let mut country_id = config.country_id.trim().to_string();
    let mut country_name = config.country_name.trim().to_string();
    if tier == "promo" && country_id.is_empty() {
        country_id = "6".to_string();
        country_name = "Indonesia — Wakanda (Indo)".to_string();
    }
    let cleaned = OtpCepatConfig {
        auto_enabled: config.auto_enabled,
        api_key: config.api_key.trim().to_string(),
        service_tier: tier,
        country_id,
        country_name,
        service_id: config.service_id.trim().to_string(),
        service_name: config.service_name.trim().to_string(),
        operator_id: if config.operator_id.trim().is_empty() {
            "random".to_string()
        } else {
            config.operator_id.trim().to_string()
        },
    };
    state.otpcepat_config = cleaned.clone();
    store.save_locked(&state)?;
    Ok(cleaned)
}

#[tauri::command]
fn save_captcha_config(
    store: State<'_, Arc<StoreState>>,
    config: CaptchaConfig,
) -> Result<CaptchaConfig, String> {
    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
    let cleaned = CaptchaConfig {
        auto_solve: config.auto_solve,
        deepgram_api_key: config.deepgram_api_key.trim().to_string(),
    };
    state.captcha_config = cleaned.clone();
    store.save_locked(&state)?;
    Ok(cleaned)
}

#[tauri::command]
async fn otpcepat_check_balance(api_key: String) -> Result<OtpCepatProfile, String> {
    tauri::async_runtime::spawn_blocking(move || otpcepat_get_balance(&api_key))
        .await
        .map_err(|e| format!("Gagal mengecek saldo OTPCepat: {e}"))?
}

#[tauri::command]
async fn otpcepat_list_countries(api_key: String) -> Result<Vec<OtpCepatCountry>, String> {
    tauri::async_runtime::spawn_blocking(move || otpcepat_get_countries(&api_key))
        .await
        .map_err(|e| format!("Gagal memuat daftar negara OTPCepat: {e}"))?
}

#[tauri::command]
async fn otpcepat_list_operators(
    api_key: String,
    country_id: String,
) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || otpcepat_get_operators(&api_key, &country_id))
        .await
        .map_err(|e| format!("Gagal memuat daftar operator OTPCepat: {e}"))?
}

#[tauri::command]
async fn otpcepat_list_services(
    api_key: String,
    country_id: String,
) -> Result<Vec<OtpCepatService>, String> {
    tauri::async_runtime::spawn_blocking(move || otpcepat_get_services(&api_key, &country_id))
        .await
        .map_err(|e| format!("Gagal memuat daftar layanan OTPCepat: {e}"))?
}

#[tauri::command]
async fn otpcepat_list_special_services(api_key: String) -> Result<Vec<OtpCepatService>, String> {
    tauri::async_runtime::spawn_blocking(move || otpcepat_get_special_services(&api_key))
        .await
        .map_err(|e| format!("Gagal memuat daftar layanan promo OTPCepat: {e}"))?
}

#[tauri::command]
async fn otpcepat_order_number(
    api_key: String,
    country_id: String,
    service_id: String,
    operator_id: String,
) -> Result<OtpCepatOrder, String> {
    tauri::async_runtime::spawn_blocking(move || {
        otpcepat_create_order(&api_key, &country_id, &service_id, &operator_id)
    })
    .await
    .map_err(|e| format!("Gagal order nomor OTPCepat: {e}"))?
}

#[tauri::command]
async fn otpcepat_check_order(
    api_key: String,
    order_id: String,
) -> Result<OtpCepatOrderStatus, String> {
    tauri::async_runtime::spawn_blocking(move || otpcepat_get_status(&api_key, &order_id))
        .await
        .map_err(|e| format!("Gagal mengecek status order OTPCepat: {e}"))?
}

#[tauri::command]
async fn otpcepat_update_order_status(
    api_key: String,
    order_id: String,
    status_code: u8,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        otpcepat_set_status(&api_key, &order_id, status_code)
    })
    .await
    .map_err(|e| format!("Gagal mengubah status order OTPCepat: {e}"))?
}

#[tauri::command]
async fn flashproxy_overview(api_key: String) -> Result<FlashProxyOverview, String> {
    tauri::async_runtime::spawn_blocking(move || flashproxy_get_overview(&api_key))
        .await
        .map_err(|e| format!("Gagal menghubungi FlashProxy API: {e}"))?
}

#[tauri::command]
async fn flashproxy_locations(
    api_key: String,
    plan_id: String,
) -> Result<FlashProxyLocations, String> {
    tauri::async_runtime::spawn_blocking(move || flashproxy_get_locations(&api_key, &plan_id))
        .await
        .map_err(|e| format!("Gagal mengambil daftar lokasi FlashProxy: {e}"))?
}

#[tauri::command]
async fn flashproxy_generate(
    api_key: String,
    plan_id: String,
    count: u32,
    country: String,
    session: String,
    sticky_minutes: u32,
    protocol: String,
    format: String,
) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        flashproxy_generate_proxies(
            &api_key,
            &plan_id,
            count,
            &country,
            &session,
            sticky_minutes,
            &protocol,
            &format,
        )
    })
    .await
    .map_err(|e| format!("Gagal generate proxy FlashProxy: {e}"))?
}

#[tauri::command]
async fn flashproxy_fixed_ips(
    api_key: String,
    plan_id: String,
    protocol: String,
    limit: u32,
) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        flashproxy_get_fixed_ips(&api_key, &plan_id, &protocol, limit)
    })
    .await
    .map_err(|e| format!("Gagal mengambil Fixed IP FlashProxy: {e}"))?
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TotpLiveCode {
    pub id: String,
    pub code: String,
    pub remaining: u64,
    pub valid: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TotpPreviewResult {
    pub secret: String,
    pub suggested_name: String,
    pub suggested_issuer: String,
    pub code: String,
    pub remaining: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportTotpResult {
    pub entries: Vec<TotpEntry>,
    pub added: usize,
}

#[tauri::command]
fn get_totp_live_codes(store: State<'_, Arc<StoreState>>) -> Vec<TotpLiveCode> {
    let entries = store
        .data
        .lock()
        .map(|s| s.totp_entries.clone())
        .unwrap_or_default();

    entries
        .into_iter()
        .map(|e| match generate_totp_now(&e.secret) {
            Some((code, remaining)) => TotpLiveCode {
                id: e.id,
                code,
                remaining,
                valid: true,
            },
            None => TotpLiveCode {
                id: e.id,
                code: String::new(),
                remaining: 0,
                valid: false,
            },
        })
        .collect()
}

#[tauri::command]
fn preview_totp_input(raw: String) -> Result<TotpPreviewResult, String> {
    let parsed = parse_totp_input(&raw)?;
    let (code, remaining) = generate_totp_now(&parsed.secret)
        .ok_or_else(|| "Gagal menghitung kode TOTP dari secret ini".to_string())?;
    Ok(TotpPreviewResult {
        secret: parsed.secret,
        suggested_name: parsed.suggested_name,
        suggested_issuer: parsed.suggested_issuer,
        code,
        remaining,
    })
}

#[tauri::command]
fn save_totp_entry(
    store: State<'_, Arc<StoreState>>,
    id: Option<String>,
    name: String,
    issuer: Option<String>,
    secret: String,
    pinned: Option<bool>,
) -> Result<Vec<TotpEntry>, String> {
    let parsed = parse_totp_input(&secret)?;
    let eff_name = {
        let t = name.trim();
        if !t.is_empty() {
            t.to_string()
        } else {
            parsed.suggested_name.trim().to_string()
        }
    };
    if eff_name.is_empty() {
        return Err("Nama akun 2FA wajib diisi".to_string());
    }
    let eff_issuer = {
        let t = issuer.unwrap_or_default();
        let trimmed = t.trim();
        if !trimmed.is_empty() {
            trimmed.to_string()
        } else {
            parsed.suggested_issuer.trim().to_string()
        }
    };
    let now = now_unix_secs();

    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;

    if let Some(target_id) = id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(existing) = state.totp_entries.iter_mut().find(|e| e.id == target_id) {
            existing.name = eff_name;
            existing.issuer = eff_issuer;
            existing.secret = parsed.secret;
            if let Some(p) = pinned {
                existing.pinned = p;
            }
            existing.updated_at = now;
            store.save_locked(&state)?;
            return Ok(state.totp_entries.clone());
        }
    }

    let mut seq = state.totp_entries.len() + 1;
    let mut new_id = format!("totp-{now}-{seq}");
    while state.totp_entries.iter().any(|e| e.id == new_id) {
        seq += 1;
        new_id = format!("totp-{now}-{seq}");
    }

    state.totp_entries.push(TotpEntry {
        id: new_id,
        name: eff_name,
        issuer: eff_issuer,
        secret: parsed.secret,
        pinned: pinned.unwrap_or(false),
        created_at: now,
        updated_at: now,
    });
    store.save_locked(&state)?;
    Ok(state.totp_entries.clone())
}

#[tauri::command]
fn delete_totp_entry(
    store: State<'_, Arc<StoreState>>,
    id: String,
) -> Result<Vec<TotpEntry>, String> {
    let target = id.trim();
    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
    let before = state.totp_entries.len();
    state.totp_entries.retain(|e| e.id != target);
    if state.totp_entries.len() != before {
        store.save_locked(&state)?;
    }
    Ok(state.totp_entries.clone())
}

#[tauri::command]
fn toggle_pin_totp_entry(
    store: State<'_, Arc<StoreState>>,
    id: String,
) -> Result<Vec<TotpEntry>, String> {
    let target = id.trim();
    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
    if let Some(entry) = state.totp_entries.iter_mut().find(|e| e.id == target) {
        entry.pinned = !entry.pinned;
        entry.updated_at = now_unix_secs();
        store.save_locked(&state)?;
    }
    Ok(state.totp_entries.clone())
}

#[tauri::command]
fn import_totp_from_credentials(
    store: State<'_, Arc<StoreState>>,
) -> Result<ImportTotpResult, String> {
    let now = now_unix_secs();
    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;

    let mut existing_secrets: HashSet<String> = state
        .totp_entries
        .iter()
        .map(|e| e.secret.trim().to_uppercase())
        .collect();

    let mut candidates: Vec<(String, String)> = state
        .account_credentials
        .values()
        .filter(|c| !c.totp_secret.trim().is_empty())
        .map(|c| (c.email.trim().to_string(), c.totp_secret.clone()))
        .collect();
    candidates.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));

    let mut added = 0usize;
    for (email, raw_secret) in candidates {
        let Ok(parsed) = parse_totp_input(&raw_secret) else {
            continue;
        };
        let key = parsed.secret.to_uppercase();
        if existing_secrets.contains(&key) {
            continue;
        }
        existing_secrets.insert(key);
        let mut seq = state.totp_entries.len() + 1;
        let mut new_id = format!("totp-{now}-{seq}");
        while state.totp_entries.iter().any(|e| e.id == new_id) {
            seq += 1;
            new_id = format!("totp-{now}-{seq}");
        }
        let name = if !email.is_empty() {
            email
        } else {
            format!("Akun Google #{seq}")
        };
        state.totp_entries.push(TotpEntry {
            id: new_id,
            name,
            issuer: "Google".to_string(),
            secret: parsed.secret,
            pinned: false,
            created_at: now,
            updated_at: now,
        });
        added += 1;
    }

    if added > 0 {
        store.save_locked(&state)?;
    }

    Ok(ImportTotpResult {
        entries: state.totp_entries.clone(),
        added,
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let store = Arc::new(StoreState::init(app.handle()));
            cleanup_all_shadow_proxy_dirs(&store.shadow_proxy_root());
            if let Ok(udd_override) = store
                .data
                .lock()
                .map(|s| s.settings.user_data_dir_override.clone())
            {
                if let Ok(udd) = resolve_user_data_dir(&udd_override) {
                    clear_all_chromebox_profile_proxies(&udd);
                }
            }
            let logger = AppLogger::new(app.handle().clone());
            logger.info("system", format!("ChromeBox v{} siap digunakan", updater::CURRENT_VERSION));
            let scanner = ScannerState::start(app.handle().clone(), Arc::clone(&store));
            let auto_login = AutoLoginState::new(
                app.handle().clone(),
                Arc::clone(&store),
                Arc::clone(&logger),
            );
            let relay = ProxyRelayManager::new();
            let bulk_create = BulkCreateState::new(
                app.handle().clone(),
                Arc::clone(&store),
                Arc::clone(&auto_login),
                Arc::clone(&relay),
                Arc::clone(&logger),
            );
            let forwarder = ForwarderState::new(
                app.handle().clone(),
                Arc::clone(&store),
                Arc::clone(&logger),
            );
            app.manage(store);
            app.manage(logger);
            app.manage(scanner);
            app.manage(auto_login);
            app.manage(bulk_create);
            app.manage(forwarder);
            app.manage(relay);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_dashboard_data,
            get_profile_avatars,
            get_open_chrome_profiles,
            launch_chrome_profile,
            restart_chrome_and_launch_profile,
            launch_custom_profile,
            launch_group_profiles,
            start_ag_scan,
            stop_ag_scan,
            get_scanner_status,
            resolve_scan_job_manual,
            set_ag_status_manual,
            open_appeal_page,
            open_chrome_extensions_page,
            open_extension_folder,
            split_account_to_new_profile,
            update_profile_meta,
            toggle_pin_profile,
            create_group,
            delete_group,
            save_custom_profile,
            delete_custom_profile,
            create_new_chrome_profile,
            delete_chrome_profile,
            get_auto_login_jobs,
            cancel_auto_login_job,
            dismiss_auto_login_job,
            start_bulk_create_profiles,
            get_bulk_create_status,
            pause_bulk_create,
            skip_bulk_create_current,
            stop_bulk_create,
            dismiss_bulk_create,
            get_totp_live_codes,
            preview_totp_input,
            save_totp_entry,
            delete_totp_entry,
            toggle_pin_totp_entry,
            import_totp_from_credentials,
            save_otpcepat_config,
            save_captcha_config,
            otpcepat_check_balance,
            otpcepat_list_countries,
            otpcepat_list_operators,
            otpcepat_list_services,
            otpcepat_list_special_services,
            otpcepat_order_number,
            otpcepat_check_order,
            otpcepat_update_order_status,
            save_mail_api_config,
            save_account_credential,
            mail_list_domains_cmd,
            mail_create_inbox_cmd,
            mail_check_inbox_cmd,
            save_forwarder_manual,
            start_gmail_forwarder,
            get_forwarder_jobs,
            cancel_forwarder_job,
            dismiss_forwarder_job,
            get_app_logs,
            clear_app_logs,
            update_settings,
            open_profile_folder,
            check_for_updates,
            download_and_install_update,
            open_external_url,
            save_proxy_config,
            toggle_proxy_default,
            toggle_profile_proxy,
            assign_next_proxy_to_profile,
            test_proxy,
            flashproxy_overview,
            flashproxy_locations,
            flashproxy_generate,
            flashproxy_fixed_ips,
        ])
        .build(tauri::generate_context!())
        .expect("error while building ChromeBox Tauri application")
        .run(|app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                let udd_override = {
                    let store = app_handle.state::<Arc<StoreState>>();
                    store
                        .data
                        .lock()
                        .ok()
                        .map(|s| s.settings.user_data_dir_override.clone())
                };
                if let Some(udd_override) = udd_override {
                    if let Ok(udd) = resolve_user_data_dir(&udd_override) {
                        clear_all_chromebox_profile_proxies(&udd);
                    }
                }
            }
        });
}
