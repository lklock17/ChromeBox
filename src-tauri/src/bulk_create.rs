use crate::auto_login::{
    parse_profile_account_input, AutoLoginOptions, AutoLoginState, ParsedAccountInput,
};
use crate::chrome::{
    delete_chrome_profile_on_disk, next_profile_directory_name, resolve_chrome_exe,
    resolve_user_data_dir, spawn_custom_profile, spawn_standard_profile,
};
use crate::logger::AppLogger;
use crate::proxy::{parse_proxy_line, ProxyRelayManager};
use crate::store::{ag_status_key, AccountCredential, CustomProfile, StoreState};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

const GROUP_NEEDS_QR: &str = "Perlu Verif QR";
const GROUP_LOGIN_FAILED: &str = "Login Gagal";

fn default_true() -> bool {
    true
}

fn default_delay_secs() -> u64 {
    2
}

#[derive(Debug, Clone)]
pub struct BulkAccountEntry {
    pub raw_line: String,
    pub parsed: ParsedAccountInput,
    pub email: String,
}

#[derive(Debug, Clone)]
pub struct BulkParseSummary {
    pub entries: Vec<BulkAccountEntry>,
    pub duplicate_count: usize,
    pub invalid_count: usize,
}

pub fn parse_bulk_account_lines(raw: &str) -> BulkParseSummary {
    let mut entries = Vec::new();
    let mut seen_emails = HashSet::new();
    let mut duplicate_count = 0usize;
    let mut invalid_count = 0usize;

    for raw_line in raw.lines() {
        let cleaned = raw_line
            .trim()
            .trim_matches(|c| matches!(c, '\u{feff}' | '\u{200b}' | '\u{200c}' | '\u{200d}'))
            .trim();
        if cleaned.is_empty() || cleaned.starts_with('#') || cleaned.starts_with("//") {
            continue;
        }
        let parsed = parse_profile_account_input(cleaned);
        let email = match &parsed {
            ParsedAccountInput::AutoLogin(creds) => creds.email.clone(),
            ParsedAccountInput::EmailOnly(em) => em.clone(),
            ParsedAccountInput::Empty => {
                invalid_count += 1;
                continue;
            }
        };
        let key = email.trim().to_lowercase();
        if key.is_empty() {
            invalid_count += 1;
            continue;
        }
        if !seen_emails.insert(key) {
            duplicate_count += 1;
            continue;
        }
        entries.push(BulkAccountEntry {
            raw_line: cleaned.to_string(),
            parsed,
            email,
        });
    }

    BulkParseSummary {
        entries,
        duplicate_count,
        invalid_count,
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkCreateOptions {
    pub raw_lines: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub use_proxy: bool,
    #[serde(default = "default_true")]
    pub skip_existing_emails: bool,
    #[serde(default = "default_true")]
    pub auto_skip_manual: bool,
    #[serde(default = "default_true")]
    pub auto_solve_captcha: bool,
    #[serde(default = "default_true")]
    pub close_window_on_finish: bool,
    #[serde(default = "default_true")]
    pub auto_tag_groups: bool,
    #[serde(default)]
    pub delete_on_hard_fail: bool,
    #[serde(default = "default_delay_secs")]
    pub delay_between_secs: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkItemResult {
    pub index: usize,
    pub email: String,
    pub raw_line: String,
    pub directory: String,
    pub is_custom: bool,
    /// "success" | "needs_qr" | "failed" | "skipped"
    pub status: String,
    pub reason: String,
    pub group_assigned: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BulkCreateSnapshot {
    pub running: bool,
    pub paused: bool,
    pub total: usize,
    pub completed: usize,
    pub current_index: usize,
    pub current_email: String,
    pub current_directory: String,
    pub current_job_id: String,
    pub current_step: String,
    pub success_count: usize,
    pub qr_count: usize,
    pub failed_count: usize,
    pub skipped_count: usize,
    pub duplicate_count: usize,
    pub invalid_count: usize,
    pub started_at: u64,
    pub updated_at: u64,
    pub results: Vec<BulkItemResult>,
}

pub struct BulkCreateState {
    app: AppHandle,
    store: Arc<StoreState>,
    auto_login: Arc<AutoLoginState>,
    relay: Arc<ProxyRelayManager>,
    logger: Arc<AppLogger>,
    snapshot: Mutex<BulkCreateSnapshot>,
    paused: AtomicBool,
    skip_current: AtomicBool,
    stop_requested: AtomicBool,
}

impl BulkCreateState {
    pub fn new(
        app: AppHandle,
        store: Arc<StoreState>,
        auto_login: Arc<AutoLoginState>,
        relay: Arc<ProxyRelayManager>,
        logger: Arc<AppLogger>,
    ) -> Arc<Self> {
        Arc::new(Self {
            app,
            store,
            auto_login,
            relay,
            logger,
            snapshot: Mutex::new(BulkCreateSnapshot::default()),
            paused: AtomicBool::new(false),
            skip_current: AtomicBool::new(false),
            stop_requested: AtomicBool::new(false),
        })
    }

    pub fn snapshot(&self) -> BulkCreateSnapshot {
        self.snapshot
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    fn emit_snapshot(&self) {
        let snap = self.snapshot();
        let _ = self.app.emit("bulk-create-updated", snap);
    }

    pub fn start(
        self: &Arc<Self>,
        options: BulkCreateOptions,
    ) -> Result<BulkCreateSnapshot, String> {
        {
            let snap = self
                .snapshot
                .lock()
                .map_err(|_| "Gagal mengunci status bulk create".to_string())?;
            if snap.running {
                return Err("Proses Bulk Buat Profil sedang berjalan.".to_string());
            }
        }

        let summary = parse_bulk_account_lines(&options.raw_lines);
        if summary.entries.is_empty() {
            return Err(
                "Tidak ada akun valid ditemukan. Gunakan format email|password|2fa, ----, atau email per baris."
                    .to_string(),
            );
        }

        // Validate Chrome executable & proxy config upfront before spawning worker
        let (chrome_exe, user_data_override) = {
            let state = self
                .store
                .data
                .lock()
                .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
            let exe = resolve_chrome_exe(&state.settings.chrome_exe_override)?;
            if options.use_proxy {
                let pc = &state.proxy_config;
                if pc.source == "flashproxy_api" {
                    if pc.flashproxy_api_key.trim().is_empty()
                        || pc.flashproxy_plan_id.trim().is_empty()
                    {
                        return Err(
                            "API Key & Plan FlashProxy belum diatur di Pengaturan → Proxy."
                                .to_string(),
                        );
                    }
                } else if pc.pool.is_empty() {
                    return Err(
                        "Daftar proxy di Pengaturan masih kosong. Isi daftar proxy atau pilih FlashProxy API."
                            .to_string(),
                    );
                }
            }
            (exe, state.settings.user_data_dir_override.clone())
        };

        self.paused.store(false, Ordering::SeqCst);
        self.skip_current.store(false, Ordering::SeqCst);
        self.stop_requested.store(false, Ordering::SeqCst);

        let now = crate::now_unix_secs();
        let initial = BulkCreateSnapshot {
            running: true,
            paused: false,
            total: summary.entries.len(),
            completed: 0,
            current_index: 0,
            current_email: String::new(),
            current_directory: String::new(),
            current_job_id: String::new(),
            current_step: format!("Memulai antrean {} akun...", summary.entries.len()),
            success_count: 0,
            qr_count: 0,
            failed_count: 0,
            skipped_count: 0,
            duplicate_count: summary.duplicate_count,
            invalid_count: summary.invalid_count,
            started_at: now,
            updated_at: now,
            results: Vec::new(),
        };

        if let Ok(mut snap) = self.snapshot.lock() {
            *snap = initial.clone();
        }
        self.logger.info(
            "login",
            format!(
                "[bulk] Memulai Bulk Buat Profil: {} akun (duplikat: {}, tidak valid: {}, proxy: {})",
                summary.entries.len(),
                summary.duplicate_count,
                summary.invalid_count,
                if options.use_proxy { "ya" } else { "tidak" }
            ),
        );
        self.emit_snapshot();

        let mgr = Arc::clone(self);
        thread::spawn(move || {
            run_bulk_worker(mgr, summary, options, chrome_exe, user_data_override);
        });

        Ok(initial)
    }

    pub fn toggle_pause(&self) -> BulkCreateSnapshot {
        let now_paused = !self.paused.load(Ordering::SeqCst);
        self.paused.store(now_paused, Ordering::SeqCst);
        if let Ok(mut snap) = self.snapshot.lock() {
            if snap.running {
                snap.paused = now_paused;
                snap.updated_at = crate::now_unix_secs();
                snap.current_step = if now_paused {
                    "Antrean dijeda — klik Lanjut untuk meneruskan".to_string()
                } else {
                    "Melanjutkan antrean...".to_string()
                };
            }
        }
        self.emit_snapshot();
        self.snapshot()
    }

    pub fn skip_current(&self) -> BulkCreateSnapshot {
        self.skip_current.store(true, Ordering::SeqCst);
        let job_id = self
            .snapshot
            .lock()
            .ok()
            .map(|s| s.current_job_id.clone())
            .unwrap_or_default();
        if !job_id.is_empty() {
            let _ = self.auto_login.cancel_job(&job_id);
        }
        self.snapshot()
    }

    pub fn stop(&self) -> BulkCreateSnapshot {
        self.stop_requested.store(true, Ordering::SeqCst);
        self.paused.store(false, Ordering::SeqCst);
        let job_id = self
            .snapshot
            .lock()
            .ok()
            .map(|s| s.current_job_id.clone())
            .unwrap_or_default();
        if !job_id.is_empty() {
            let _ = self.auto_login.cancel_job(&job_id);
        }
        if let Ok(mut snap) = self.snapshot.lock() {
            if snap.running {
                snap.paused = false;
                snap.current_step = "Menghentikan antrean bulk...".to_string();
                snap.updated_at = crate::now_unix_secs();
            }
        }
        self.emit_snapshot();
        self.snapshot()
    }

    pub fn dismiss(&self) -> BulkCreateSnapshot {
        if let Ok(mut snap) = self.snapshot.lock() {
            if !snap.running {
                *snap = BulkCreateSnapshot::default();
            }
        }
        self.emit_snapshot();
        self.snapshot()
    }
}

fn ensure_group_exists(groups: &mut Vec<String>, group_name: &str) {
    let trimmed = group_name.trim();
    if trimmed.is_empty() {
        return;
    }
    if !groups.iter().any(|g| g.eq_ignore_ascii_case(trimmed)) {
        groups.push(trimmed.to_string());
    }
}

fn update_profile_group_and_note(
    store: &Arc<StoreState>,
    is_custom: bool,
    dir_or_id: &str,
    group_name: &str,
    note_text: &str,
) {
    if let Ok(mut state) = store.data.lock() {
        ensure_group_exists(&mut state.groups, group_name);
        if is_custom {
            if let Some(cp) = state.custom_profiles.iter_mut().find(|c| c.id == dir_or_id) {
                if !group_name.trim().is_empty() {
                    cp.group = group_name.trim().to_string();
                }
                if !note_text.trim().is_empty() {
                    cp.note = note_text.trim().to_string();
                }
            }
        } else {
            let meta = state.profiles.entry(dir_or_id.to_string()).or_default();
            if !group_name.trim().is_empty() {
                meta.group = group_name.trim().to_string();
            }
            if !note_text.trim().is_empty() {
                meta.note = note_text.trim().to_string();
            }
        }
        let _ = store.save_locked(&state);
    }
}

fn remove_failed_profile(
    store: &Arc<StoreState>,
    user_data_override: &str,
    is_custom: bool,
    dir_or_id: &str,
) {
    let remove_folder = {
        let mut state = match store.data.lock() {
            Ok(s) => s,
            Err(_) => return,
        };
        let folder_to_delete = if is_custom {
            let mut found_path = None;
            if let Some(pos) = state.custom_profiles.iter().position(|c| c.id == dir_or_id) {
                let removed = state.custom_profiles.remove(pos);
                if removed
                    .user_data_dir
                    .to_lowercase()
                    .contains("proxy_profiles")
                {
                    found_path = Some(PathBuf::from(removed.user_data_dir));
                }
            }
            found_path
        } else {
            state.profiles.remove(dir_or_id);
            let prefix = format!("{dir_or_id}::");
            state.ag_statuses.retain(|k, _| !k.starts_with(&prefix));
            state.account_plans.retain(|k, _| !k.starts_with(&prefix));
            state
                .account_credentials
                .retain(|k, _| !k.starts_with(&prefix));
            state.forwarders.retain(|k, _| !k.starts_with(&prefix));
            None
        };
        let _ = store.save_locked(&state);
        folder_to_delete
    };

    if is_custom {
        if let Some(path) = remove_folder {
            let _ = fs::remove_dir_all(&path);
        }
    } else if let Ok(udd) = resolve_user_data_dir(user_data_override) {
        let _ = delete_chrome_profile_on_disk(&udd, dir_or_id);
    }
}

fn create_profile_for_entry(
    mgr: &BulkCreateState,
    entry: &BulkAccountEntry,
    options: &BulkCreateOptions,
    user_data_override: &str,
) -> Result<(bool, String, String, String), String> {
    // Returns (is_custom, directory_or_id, launch_target_dir, proxy_arg)
    let base_group = options.group.trim().to_string();
    let now = crate::now_unix_secs();

    if options.use_proxy {
        let chosen = tauri::async_runtime::block_on(crate::acquire_proxy_from_settings(Arc::clone(
            &mgr.store,
        )))?;
        let parsed_proxy = parse_proxy_line(&chosen)?;

        let custom_entry = {
            let mut state = mgr
                .store
                .data
                .lock()
                .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
            let proxy_root = mgr.store.proxy_profiles_root();
            let profile_dir =
                crate::next_proxy_profile_dir(&proxy_root, Some(&entry.email), "bulk-proxy");
            fs::create_dir_all(&profile_dir)
                .map_err(|e| format!("Gagal membuat folder profil proxy: {e}"))?;

            let id = format!("proxy-{now}-{}", state.custom_profiles.len() + 1);
            ensure_group_exists(&mut state.groups, &base_group);
            let cp = CustomProfile {
                id: id.clone(),
                name: entry.email.clone(),
                user_data_dir: profile_dir.to_string_lossy().to_string(),
                group: base_group.clone(),
                note: String::new(),
                startup_url: String::new(),
                extra_args: String::new(),
                proxy_enabled: true,
                proxy_raw: chosen.clone(),
                plan_override: String::new(),
                pinned: false,
                last_launched: now,
                launch_count: 1,
            };
            state.custom_profiles.push(cp.clone());

            if let ParsedAccountInput::AutoLogin(ref creds) = entry.parsed {
                let cred_key = ag_status_key(&id, &creds.email);
                state.account_credentials.insert(
                    cred_key,
                    AccountCredential {
                        email: creds.email.clone(),
                        password: creds.password.clone(),
                        totp_secret: creds.totp_secret.clone(),
                        updated_at: now,
                    },
                );
            }
            mgr.store.save_locked(&state)?;
            cp
        };

        let relay_port = mgr
            .relay
            .ensure_profile_relay(&format!("custom::{}", custom_entry.id), &parsed_proxy)?;
        let proxy_arg = crate::format_relay_proxy_arg(relay_port);
        return Ok((
            true,
            custom_entry.id,
            custom_entry.user_data_dir,
            proxy_arg,
        ));
    }

    let reusable_dir =
        crate::find_reusable_empty_standard_profile(&mgr.store, user_data_override, &entry.email);

    let target_dir = {
        let mut state = mgr
            .store
            .data
            .lock()
            .map_err(|_| "Gagal mengunci state aplikasi".to_string())?;
        let user_data_dir = resolve_user_data_dir(user_data_override)?;
        let dir = reusable_dir
            .clone()
            .unwrap_or_else(|| next_profile_directory_name(&user_data_dir, None));
        ensure_group_exists(&mut state.groups, &base_group);

        let meta = state.profiles.entry(dir.clone()).or_default();
        meta.alias = entry.email.clone();
        if !base_group.is_empty() {
            meta.group = base_group.clone();
        } else if reusable_dir.is_some()
            && matches!(meta.group.as_str(), GROUP_NEEDS_QR | GROUP_LOGIN_FAILED)
        {
            meta.group.clear();
        }
        if reusable_dir.is_some() {
            meta.note.clear();
        }
        meta.last_launched = now;
        meta.launch_count = meta.launch_count.saturating_add(1);

        if let ParsedAccountInput::AutoLogin(ref creds) = entry.parsed {
            let cred_key = ag_status_key(&dir, &creds.email);
            state.account_credentials.insert(
                cred_key,
                AccountCredential {
                    email: creds.email.clone(),
                    password: creds.password.clone(),
                    totp_secret: creds.totp_secret.clone(),
                    updated_at: now,
                },
            );
        }
        mgr.store.save_locked(&state)?;
        dir
    };

    Ok((false, target_dir.clone(), target_dir, String::new()))
}

fn run_bulk_worker(
    mgr: Arc<BulkCreateState>,
    summary: BulkParseSummary,
    options: BulkCreateOptions,
    chrome_exe: PathBuf,
    user_data_override: String,
) {
    let total = summary.entries.len();
    let delay_secs = options.delay_between_secs.clamp(1, 15);
    let mut existing_emails = if options.skip_existing_emails {
        crate::collect_existing_profile_emails(&mgr.store, &user_data_override)
    } else {
        std::collections::HashMap::new()
    };

    for (idx, entry) in summary.entries.into_iter().enumerate() {
        if mgr.stop_requested.load(Ordering::SeqCst) {
            break;
        }
        while mgr.paused.load(Ordering::SeqCst) && !mgr.stop_requested.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(300));
        }
        if mgr.stop_requested.load(Ordering::SeqCst) {
            break;
        }

        mgr.skip_current.store(false, Ordering::SeqCst);
        let display_index = idx + 1;

        let email_key = entry.email.trim().to_lowercase();
        if options.skip_existing_emails {
            if let Some(existing_label) = existing_emails.get(&email_key).cloned() {
                let reason = format!("Auto-skip: email sudah login di profil {existing_label}");
                mgr.logger.info(
                    "login",
                    format!(
                        "[bulk] [{display_index}/{total}] Auto-skip {} — sudah login di profil {existing_label}",
                        entry.email
                    ),
                );
                if let Ok(mut snap) = mgr.snapshot.lock() {
                    snap.current_index = display_index;
                    snap.current_email = entry.email.clone();
                    snap.current_directory = existing_label.clone();
                    snap.current_job_id.clear();
                    snap.current_step = format!(
                        "[{display_index}/{total}] Auto-skip {} (sudah ada di {existing_label})",
                        entry.email
                    );
                    snap.skipped_count += 1;
                    snap.completed += 1;
                    snap.results.push(BulkItemResult {
                        index: display_index,
                        email: entry.email,
                        raw_line: entry.raw_line,
                        directory: existing_label.clone(),
                        is_custom: existing_label.contains("(Custom)"),
                        status: "skipped".to_string(),
                        reason,
                        group_assigned: String::new(),
                    });
                    snap.updated_at = crate::now_unix_secs();
                }
                mgr.emit_snapshot();
                continue;
            }
        }

        if let Ok(mut snap) = mgr.snapshot.lock() {
            snap.current_index = display_index;
            snap.current_email = entry.email.clone();
            snap.current_directory.clear();
            snap.current_job_id.clear();
            snap.current_step = format!(
                "[{display_index}/{total}] Membuat profil untuk {}...",
                entry.email
            );
            snap.updated_at = crate::now_unix_secs();
        }
        mgr.emit_snapshot();

        let (is_custom, dir_id, launch_dir, proxy_arg) =
            match create_profile_for_entry(&mgr, &entry, &options, &user_data_override) {
                Ok(v) => v,
                Err(err) => {
                    mgr.logger.error(
                        "login",
                        format!("[bulk] Gagal membuat profil untuk {}: {err}", entry.email),
                    );
                    if let Ok(mut snap) = mgr.snapshot.lock() {
                        snap.failed_count += 1;
                        snap.completed += 1;
                        snap.results.push(BulkItemResult {
                            index: display_index,
                            email: entry.email.clone(),
                            raw_line: entry.raw_line.clone(),
                            directory: String::new(),
                            is_custom: options.use_proxy,
                            status: "failed".to_string(),
                            reason: err,
                            group_assigned: String::new(),
                        });
                        snap.updated_at = crate::now_unix_secs();
                    }
                    mgr.emit_snapshot();
                    continue;
                }
            };

        if let Ok(mut snap) = mgr.snapshot.lock() {
            snap.current_directory = dir_id.clone();
            snap.updated_at = crate::now_unix_secs();
        }
        mgr.emit_snapshot();

        let (status, reason, mut group_assigned) = match &entry.parsed {
            ParsedAccountInput::EmailOnly(em) => {
                let spawn_res = if is_custom {
                    spawn_custom_profile(&chrome_exe, &launch_dir, false, &proxy_arg, "")
                } else {
                    spawn_standard_profile(
                        &chrome_exe,
                        &user_data_override,
                        &launch_dir,
                        false,
                        &proxy_arg,
                        "",
                    )
                };
                match spawn_res {
                    Ok(()) => {
                        thread::sleep(Duration::from_millis(1200));
                        (
                            "success".to_string(),
                            format!("Profil dibuat & dinamai {em} (email saja)"),
                            options.group.trim().to_string(),
                        )
                    }
                    Err(e) => ("failed".to_string(), e, String::new()),
                }
            }
            ParsedAccountInput::AutoLogin(creds) => {
                let job_res = mgr.auto_login.start_job_with_options(
                    chrome_exe.clone(),
                    user_data_override.clone(),
                    launch_dir.clone(),
                    creds.clone(),
                    is_custom,
                    proxy_arg.clone(),
                    AutoLoginOptions {
                        auto_skip_manual: options.auto_skip_manual,
                        close_window_on_finish: options.close_window_on_finish,
                        timeout_secs: 150,
                        auto_solve_captcha: options.auto_solve_captcha,
                    },
                );

                match job_res {
                    Err(e) => ("failed".to_string(), e, String::new()),
                    Ok(job) => {
                        let job_id = job.job_id.clone();
                        if let Ok(mut snap) = mgr.snapshot.lock() {
                            snap.current_job_id = job_id.clone();
                            snap.current_step = job.step.clone();
                            snap.updated_at = crate::now_unix_secs();
                        }
                        mgr.emit_snapshot();

                        let mut last_step = job.step.clone();

                        let (final_status, final_reason) = loop {
                            thread::sleep(Duration::from_millis(400));
                            let latest = mgr.auto_login.get_job(&job_id);
                            let live_status = latest
                                .as_ref()
                                .map(|j| j.status.as_str())
                                .unwrap_or("cancelled");
                            let live_step = latest
                                .as_ref()
                                .map(|j| j.step.clone())
                                .unwrap_or_else(|| "Dibatalkan".to_string());

                            if mgr.stop_requested.load(Ordering::SeqCst) {
                                let _ = mgr.auto_login.cancel_job(&job_id);
                                break (
                                    "skipped".to_string(),
                                    "Dihentikan oleh pengguna".to_string(),
                                );
                            }

                            if mgr.skip_current.load(Ordering::SeqCst) {
                                let was_waiting_manual = live_status == "waiting_manual";
                                let _ = mgr.auto_login.cancel_job(&job_id);
                                if was_waiting_manual {
                                    break (
                                        "needs_qr".to_string(),
                                        "Dilewati manual saat verifikasi QR / HP".to_string(),
                                    );
                                }
                                break (
                                    "skipped".to_string(),
                                    "Dilewati oleh pengguna".to_string(),
                                );
                            }

                            if live_step != last_step {
                                last_step = live_step.clone();
                                if let Ok(mut snap) = mgr.snapshot.lock() {
                                    snap.current_step = live_step.clone();
                                    snap.updated_at = crate::now_unix_secs();
                                }
                                mgr.emit_snapshot();
                            }

                            match live_status {
                                "success" => {
                                    break ("success".to_string(), live_step);
                                }
                                "needs_manual" => {
                                    break ("needs_qr".to_string(), live_step);
                                }
                                "failed" => {
                                    break ("failed".to_string(), live_step);
                                }
                                "cancelled" => {
                                    break ("skipped".to_string(), live_step);
                                }
                                _ => {}
                            }
                        };

                        let _ = mgr.auto_login.dismiss_job(&job_id);
                        (final_status, final_reason, options.group.trim().to_string())
                    }
                }
            }
            ParsedAccountInput::Empty => (
                "skipped".to_string(),
                "Format baris tidak valid".to_string(),
                String::new(),
            ),
        };

        // Post-login grouping / cleanup while preserving profile name = email
        if status == "needs_qr" && options.auto_tag_groups {
            group_assigned = GROUP_NEEDS_QR.to_string();
            update_profile_group_and_note(
                &mgr.store,
                is_custom,
                &dir_id,
                GROUP_NEEDS_QR,
                &format!("Perlu Verif QR / Manual: {reason}"),
            );
        } else if status == "failed" {
            if options.delete_on_hard_fail {
                remove_failed_profile(&mgr.store, &user_data_override, is_custom, &dir_id);
                group_assigned = "(dihapus)".to_string();
            } else if options.auto_tag_groups {
                group_assigned = GROUP_LOGIN_FAILED.to_string();
                update_profile_group_and_note(
                    &mgr.store,
                    is_custom,
                    &dir_id,
                    GROUP_LOGIN_FAILED,
                    &reason,
                );
            }
        }

        if status == "success" {
            existing_emails.insert(email_key, dir_id.clone());
        }

        mgr.logger.info(
            "login",
            format!(
                "[bulk] [{display_index}/{total}] {} ({}) → {} ({})",
                entry.email, dir_id, status, reason
            ),
        );

        if let Ok(mut snap) = mgr.snapshot.lock() {
            match status.as_str() {
                "success" => snap.success_count += 1,
                "needs_qr" => snap.qr_count += 1,
                "failed" => snap.failed_count += 1,
                _ => snap.skipped_count += 1,
            }
            snap.completed += 1;
            snap.current_job_id.clear();
            snap.results.push(BulkItemResult {
                index: display_index,
                email: entry.email,
                raw_line: entry.raw_line,
                directory: dir_id,
                is_custom,
                status,
                reason,
                group_assigned,
            });
            snap.updated_at = crate::now_unix_secs();
        }
        mgr.emit_snapshot();

        if mgr.stop_requested.load(Ordering::SeqCst) {
            break;
        }
        if display_index < total {
            let mut waited = 0u64;
            while waited < delay_secs * 1000 && !mgr.stop_requested.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(250));
                waited += 250;
            }
        }
    }

    let was_stopped = mgr.stop_requested.load(Ordering::SeqCst);
    let summary_log = if let Ok(mut snap) = mgr.snapshot.lock() {
        snap.running = false;
        snap.paused = false;
        snap.current_email.clear();
        snap.current_directory.clear();
        snap.current_job_id.clear();
        snap.current_step = if was_stopped {
            format!(
                "Dihentikan: {}/{} diproses (Sukses: {}, Verif QR: {}, Gagal: {}, Skip: {})",
                snap.completed,
                snap.total,
                snap.success_count,
                snap.qr_count,
                snap.failed_count,
                snap.skipped_count
            )
        } else {
            format!(
                "Selesai: {}/{} diproses (Sukses: {}, Verif QR: {}, Gagal: {}, Skip: {})",
                snap.completed,
                snap.total,
                snap.success_count,
                snap.qr_count,
                snap.failed_count,
                snap.skipped_count
            )
        };
        snap.updated_at = crate::now_unix_secs();
        snap.current_step.clone()
    } else {
        "Bulk selesai".to_string()
    };
    mgr.logger.info("login", format!("[bulk] {summary_log}"));
    mgr.emit_snapshot();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_bulk_account_lines_60_plus_and_dedup() {
        let mut lines = Vec::new();
        lines.push("# komentar".to_string());
        lines.push("// catatan".to_string());
        lines.push("".to_string());
        for i in 1..=65 {
            if i % 3 == 0 {
                lines.push(format!("user{i}@gmail.com----pw{i}----rec{i}@yahoo.com----JBSWY3DPEHPK3PXP"));
            } else if i % 5 == 0 {
                lines.push(format!("user{i}@gmail.com"));
            } else {
                lines.push(format!("user{i}@gmail.com|Pass{i}!|JBSWY3DPEHPK3PXP"));
            }
        }
        // Duplicates (case-insensitive)
        lines.push("USER1@gmail.com|Pass1!|JBSWY3DPEHPK3PXP".to_string());
        lines.push("user2@gmail.com".to_string());
        // Invalid line
        lines.push("bukan email atau format akun".to_string());

        let summary = parse_bulk_account_lines(&lines.join("\n"));
        assert_eq!(summary.entries.len(), 65);
        assert_eq!(summary.duplicate_count, 2);
        assert_eq!(summary.invalid_count, 1);
        assert_eq!(summary.entries[0].email, "user1@gmail.com");
        assert_eq!(summary.entries[64].email, "user65@gmail.com");
    }

    #[test]
    fn test_extract_email_from_parsed_and_skip_matching() {
        let p_login = parse_profile_account_input("Alice@Gmail.com|Pass123|JBSWY3DPEHPK3PXP");
        let p_email = parse_profile_account_input("bob@gmail.com");
        let p_empty = parse_profile_account_input("Nama Profil Biasa");
        assert_eq!(crate::extract_email_from_parsed(&p_login), Some("Alice@Gmail.com"));
        assert_eq!(crate::extract_email_from_parsed(&p_email), Some("bob@gmail.com"));
        assert_eq!(crate::extract_email_from_parsed(&p_empty), None);

        let mut existing = std::collections::HashMap::new();
        existing.insert("alice@gmail.com".to_string(), "Profile 4".to_string());
        let key = crate::extract_email_from_parsed(&p_login)
            .unwrap()
            .trim()
            .to_lowercase();
        assert_eq!(existing.get(&key).map(String::as_str), Some("Profile 4"));
    }
}
