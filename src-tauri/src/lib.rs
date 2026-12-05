mod auto_login;
mod chrome;
mod scanner;
mod store;
mod uia_scanner;
mod updater;

use auto_login::{
    looks_like_account_input, parse_profile_account_input, AutoLoginJobSnapshot, AutoLoginState,
    ParsedAccountInput,
};

use chrome::{
    delete_chrome_profile_on_disk, load_avatars_batch, next_profile_directory_name,
    open_in_explorer, read_chrome_profiles, resolve_chrome_exe, resolve_user_data_dir,
    spawn_custom_profile, spawn_standard_profile, GoogleAccountInfo, RawChromeProfile,
};
use scanner::{build_appeal_url, percent_encode_query, ScanQueueSnapshot, ScanTarget, ScannerState};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use store::{AgStatusRecord, AppSettings, CustomProfile, ProfileMeta, StoreState};
use tauri::{Manager, State};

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
        last_launched: m.last_launched,
        launch_count: m.launch_count,
    }
}

#[tauri::command]
async fn get_dashboard_data(
    store: State<'_, Arc<StoreState>>,
    scanner: State<'_, Arc<ScannerState>>,
    auto_login: State<'_, Arc<AutoLoginState>>,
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

    let meta = state.profiles.entry(directory.clone()).or_default();
    let extra_args = meta.extra_args.clone();
    let url = url_override
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| meta.startup_url.clone());

    spawn_standard_profile(
        &chrome_exe,
        &user_data_override,
        &directory,
        incognito,
        &extra_args,
        &url,
    )?;

    meta.last_launched = now_unix_secs();
    meta.launch_count = meta.launch_count.saturating_add(1);
    store.save_locked(&state)?;
    Ok(())
}

#[tauri::command]
fn launch_custom_profile(
    store: State<Arc<StoreState>>,
    id: String,
    incognito: bool,
    url_override: Option<String>,
) -> Result<(), String> {
    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;

    let chrome_exe = resolve_chrome_exe(&state.settings.chrome_exe_override)?;
    let entry = state
        .custom_profiles
        .iter_mut()
        .find(|p| p.id == id)
        .ok_or_else(|| "Profil custom tidak ditemukan".to_string())?;

    let url = url_override
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| entry.startup_url.clone());

    spawn_custom_profile(
        &chrome_exe,
        &entry.user_data_dir,
        incognito,
        &entry.extra_args,
        &url,
    )?;

    entry.last_launched = now_unix_secs();
    entry.launch_count = entry.launch_count.saturating_add(1);
    store.save_locked(&state)?;
    Ok(())
}

#[tauri::command]
fn launch_group_profiles(store: State<Arc<StoreState>>, group: String) -> Result<usize, String> {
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
    let existing: HashMap<String, RawChromeProfile> = read_chrome_profiles(&user_data_dir)
        .unwrap_or_default()
        .into_iter()
        .map(|p| (p.directory.clone(), p))
        .collect();

    let mut standard_jobs: Vec<(String, String, String)> = Vec::new();
    let now = now_unix_secs();

    for (dir, meta) in state.profiles.iter_mut() {
        if meta.group.eq_ignore_ascii_case(&target_group) && existing.contains_key(dir) {
            standard_jobs.push((dir.clone(), meta.extra_args.clone(), meta.startup_url.clone()));
            meta.last_launched = now;
            meta.launch_count = meta.launch_count.saturating_add(1);
        }
    }

    let mut custom_jobs: Vec<(String, String, String)> = Vec::new();
    for cp in state.custom_profiles.iter_mut() {
        if cp.group.eq_ignore_ascii_case(&target_group) {
            custom_jobs.push((
                cp.user_data_dir.clone(),
                cp.extra_args.clone(),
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
        for (dir, extra_args, url) in standard_jobs {
            let _ = spawn_standard_profile(
                &chrome_exe,
                &user_data_override,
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

    let meta = state.profiles.entry(directory).or_default();
    meta.pinned = update.pinned;
    meta.alias = update.alias.trim().to_string();
    meta.group = clean_group;
    meta.note = update.note.trim().to_string();
    meta.startup_url = update.startup_url.trim().to_string();
    meta.extra_args = update.extra_args.trim().to_string();
    meta.plan_override = update.plan_override.trim().to_string();

    store.save_locked(&state)?;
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
    mut profile: CustomProfile,
) -> Result<Vec<CustomProfile>, String> {
    profile.name = profile.name.trim().to_string();
    profile.user_data_dir = profile.user_data_dir.trim().to_string();
    profile.group = profile.group.trim().to_string();
    profile.note = profile.note.trim().to_string();
    profile.startup_url = profile.startup_url.trim().to_string();
    profile.extra_args = profile.extra_args.trim().to_string();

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
    Ok(state.custom_profiles.clone())
}

#[tauri::command]
fn delete_custom_profile(
    store: State<Arc<StoreState>>,
    id: String,
) -> Result<Vec<CustomProfile>, String> {
    let mut state = store
        .data
        .lock()
        .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
    state.custom_profiles.retain(|p| p.id != id);
    store.save_locked(&state)?;
    Ok(state.custom_profiles.clone())
}

#[tauri::command]
fn create_new_chrome_profile(
    store: State<Arc<StoreState>>,
    auto_login: State<Arc<AutoLoginState>>,
    folder_name: Option<String>,
    account_input: Option<String>,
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

    let parsed = parse_profile_account_input(&account_raw);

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
            ParsedAccountInput::Empty => {}
        }

        (
            chrome_exe,
            state.settings.user_data_dir_override.clone(),
            target_dir,
        )
    };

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
            })
        }
        ParsedAccountInput::AutoLogin(creds) => {
            let email = creds.email.clone();
            let snap =
                auto_login.start_job(chrome_exe, user_data_override, target_dir.clone(), creds)?;
            Ok(CreateProfileResult {
                directory: target_dir,
                mode: "auto_login".to_string(),
                email,
                job_id: Some(snap.job_id),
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let store = Arc::new(StoreState::init(app.handle()));
            let scanner = ScannerState::start(app.handle().clone(), Arc::clone(&store));
            let auto_login = AutoLoginState::new(app.handle().clone());
            app.manage(store);
            app.manage(scanner);
            app.manage(auto_login);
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
        ])
        .run(tauri::generate_context!())
        .expect("error while running ChromeBox Tauri application");
}
