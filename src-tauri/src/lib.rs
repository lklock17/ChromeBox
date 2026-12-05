mod auto_login;
mod chrome;
mod proxy;
mod scanner;
mod store;
mod uia_scanner;
mod updater;

use auto_login::{
    looks_like_account_input, parse_profile_account_input, AutoLoginJobSnapshot, AutoLoginState,
    ParsedAccountInput,
};

use chrome::{
    cleanup_shadow_proxy_dir, delete_chrome_profile_on_disk, load_avatars_batch,
    next_profile_directory_name, open_in_explorer, prepare_shadow_proxy_user_data_dir,
    read_chrome_profiles, resolve_chrome_exe, resolve_user_data_dir, spawn_custom_profile,
    spawn_standard_profile, GoogleAccountInfo, RawChromeProfile,
};
use proxy::{
    flashproxy_generate_proxies, flashproxy_get_fixed_ips, flashproxy_get_locations,
    flashproxy_get_overview, parse_proxy_line, parse_proxy_list, test_proxy_connection,
    FlashProxyLocations, FlashProxyOverview, ProxyRelayManager, ProxyTestResult,
};
use scanner::{build_appeal_url, percent_encode_query, ScanQueueSnapshot, ScanTarget, ScannerState};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use store::{AgStatusRecord, AppSettings, CustomProfile, ProfileMeta, ProxyConfig, StoreState};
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
pub struct DashboardPayload {
    pub profiles: Vec<ProfileEntry>,
    pub custom_profiles: Vec<CustomProfile>,
    pub groups: Vec<String>,
    pub settings: AppSettings,
    pub proxy_config: ProxyConfig,
    pub active_relays: usize,
    pub ag_statuses: HashMap<String, AgStatusRecord>,
    pub scanner: ScanQueueSnapshot,
    pub auto_login_jobs: Vec<AutoLoginJobSnapshot>,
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
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvatarRequest {
    pub directory: String,
    pub avatar_file: String,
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

fn now_unix_secs() -> u64 {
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

fn format_relay_proxy_arg(local_port: u16) -> String {
    format!("--proxy-server=http://127.0.0.1:{local_port} --proxy-bypass-list=localhost;127.0.0.1")
}

fn resolve_profile_proxy_arg(
    relay: &ProxyRelayManager,
    profile_key: &str,
    proxy_enabled: bool,
    proxy_raw: &str,
    pool: &[String],
) -> Result<Option<String>, String> {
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
    Ok(Some(format_relay_proxy_arg(port)))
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

fn next_proxy_profile_dir(root: &PathBuf, preferred: Option<&str>, fallback_prefix: &str) -> PathBuf {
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

        DashboardPayload {
            profiles,
            custom_profiles: snapshot.custom_profiles,
            groups: snapshot.groups,
            settings: snapshot.settings,
            proxy_config: snapshot.proxy_config,
            active_relays,
            ag_statuses: snapshot.ag_statuses,
            scanner: scan_snap,
            auto_login_jobs: login_snap,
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

    let user_data_dir = resolve_user_data_dir(&user_data_override)?;
    let targets: Vec<(String, String)> = requests
        .into_iter()
        .map(|r| (r.directory, r.avatar_file))
        .collect();

    tauri::async_runtime::spawn_blocking(move || load_avatars_batch(&user_data_dir, targets))
        .await
        .map_err(|e| format!("Gagal memuat avatar: {e}"))
}

#[tauri::command]
fn launch_chrome_profile(
    store: State<Arc<StoreState>>,
    relay: State<Arc<ProxyRelayManager>>,
    directory: String,
    incognito: bool,
    url_override: Option<String>,
) -> Result<(), String> {
    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;

    let chrome_exe = resolve_chrome_exe(&state.settings.chrome_exe_override)?;
    let user_data_override = state.settings.user_data_dir_override.clone();
    let pool_snapshot = state.proxy_config.pool.clone();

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
    let proxy_arg = resolve_profile_proxy_arg(
        &relay,
        &profile_key,
        proxy_enabled,
        &proxy_raw,
        &pool_snapshot,
    )?;

    let (effective_udd, combined_args) = if proxy_enabled {
        let real_udd = resolve_user_data_dir(&user_data_override)?;
        let shadow_dir = prepare_shadow_proxy_user_data_dir(
            &store.shadow_proxy_root(),
            &real_udd,
            &directory,
        )?;
        let iso_base = combine_extra_args(&base_args, Some("--no-first-run --no-default-browser-check"));
        (
            shadow_dir.to_string_lossy().to_string(),
            combine_extra_args(&iso_base, proxy_arg.as_deref()),
        )
    } else {
        (
            user_data_override,
            combine_extra_args(&base_args, proxy_arg.as_deref()),
        )
    };

    let url = url_override
        .filter(|u| !u.trim().is_empty())
        .unwrap_or(startup_url);

    spawn_standard_profile(
        &chrome_exe,
        &effective_udd,
        &directory,
        incognito,
        &combined_args,
        &url,
    )?;

    let meta = state.profiles.entry(directory).or_default();
    meta.last_launched = now_unix_secs();
    meta.launch_count = meta.launch_count.saturating_add(1);
    store.save_locked(&state)?;
    Ok(())
}

#[tauri::command]
fn launch_custom_profile(
    store: State<Arc<StoreState>>,
    relay: State<Arc<ProxyRelayManager>>,
    id: String,
    incognito: bool,
    url_override: Option<String>,
) -> Result<(), String> {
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
    Ok(())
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
            let proxy_arg = resolve_profile_proxy_arg(
                &relay,
                &proxy_key,
                meta.proxy_enabled,
                &meta.proxy_raw,
                &pool_snapshot,
            )?;
            let (eff_udd, combined_args) = if meta.proxy_enabled {
                let shadow_dir = prepare_shadow_proxy_user_data_dir(
                    &store.shadow_proxy_root(),
                    &user_data_dir,
                    dir,
                )?;
                let iso_base = combine_extra_args(
                    &meta.extra_args,
                    Some("--no-first-run --no-default-browser-check"),
                );
                (
                    shadow_dir.to_string_lossy().to_string(),
                    combine_extra_args(&iso_base, proxy_arg.as_deref()),
                )
            } else {
                (
                    user_data_override.clone(),
                    combine_extra_args(&meta.extra_args, proxy_arg.as_deref()),
                )
            };
            standard_jobs.push((
                eff_udd,
                dir.clone(),
                combined_args,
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

    store.save_locked(&state)?;
    if let Some(parsed) = parsed_opt {
        relay.update_profile_relay_if_running(&format!("standard::{directory}"), &parsed);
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

    let target_id = profile.id.clone();
    if let Some(existing) = state.custom_profiles.iter_mut().find(|p| p.id == profile.id) {
        profile.last_launched = existing.last_launched;
        profile.launch_count = existing.launch_count;
        *existing = profile;
    } else {
        if profile.id.trim().is_empty() {
            profile.id = format!("custom-{}", now_unix_secs());
        }
        state.custom_profiles.push(profile);
    }

    store.save_locked(&state)?;
    if let Some(parsed) = parsed_opt {
        if !target_id.trim().is_empty() {
            relay.update_profile_relay_if_running(&format!("custom::{target_id}"), &parsed);
        }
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
    store.save_locked(&state)?;
    let remaining = state.custom_profiles.clone();
    drop(state);

    if let Some(dir) = dir_to_remove {
        let _ = fs::remove_dir_all(dir);
    }

    Ok(remaining)
}

async fn acquire_proxy_from_settings(store: Arc<StoreState>) -> Result<String, String> {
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
                note: format!("Proxy: {proxy_label}"),
                startup_url: String::new(),
                extra_args: String::new(),
                proxy_enabled: true,
                proxy_raw: chosen.clone(),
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

    let (chrome_exe, user_data_override, target_dir) = {
        let mut state = store
            .data
            .lock()
            .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
        let chrome_exe = resolve_chrome_exe(&state.settings.chrome_exe_override)?;
        let user_data_dir = resolve_user_data_dir(&state.settings.user_data_dir_override)?;
        let target_dir = next_profile_directory_name(&user_data_dir, folder_opt.as_deref());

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
fn delete_chrome_profile(store: State<Arc<StoreState>>, directory: String) -> Result<(), String> {
    let dir_clean = directory.trim().to_string();
    let user_data_dir = {
        let state = store
            .data
            .lock()
            .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
        resolve_user_data_dir(&state.settings.user_data_dir_override)?
    };

    cleanup_shadow_proxy_dir(&store.shadow_proxy_root(), &dir_clean);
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
            entry.proxy_enabled = false;
        } else {
            let meta = state.profiles.entry(id).or_default();
            meta.proxy_enabled = false;
        }
        store.save_locked(&state)?;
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let store = Arc::new(StoreState::init(app.handle()));
            let scanner = ScannerState::start(app.handle().clone(), Arc::clone(&store));
            let auto_login = AutoLoginState::new(app.handle().clone());
            let relay = ProxyRelayManager::new();
            app.manage(store);
            app.manage(scanner);
            app.manage(auto_login);
            app.manage(relay);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_dashboard_data,
            get_profile_avatars,
            launch_chrome_profile,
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
        .run(tauri::generate_context!())
        .expect("error while running ChromeBox Tauri application");
}
