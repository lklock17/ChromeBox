use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

fn default_view_mode() -> String {
    "grid".to_string()
}

fn default_sort_by() -> String {
    "recent".to_string()
}

fn default_scan_threads() -> usize {
    3
}

fn default_true() -> bool {
    true
}

pub fn ag_status_key(directory: &str, email: &str) -> String {
    let dir = directory.trim();
    let em = email.trim().to_lowercase();
    if em.is_empty() {
        format!("{dir}::__profile__")
    } else {
        format!("{dir}::{em}")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AgStatusRecord {
    /// "active" | "suspended" | "need_manual" | ""
    pub status: String,
    #[serde(default)]
    pub checked_at: u64,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub appealed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProfileMeta {
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub alias: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub startup_url: String,
    #[serde(default)]
    pub extra_args: String,
    #[serde(default)]
    pub plan_override: String,
    #[serde(default)]
    pub proxy_enabled: bool,
    #[serde(default)]
    pub proxy_raw: String,
    #[serde(default)]
    pub last_launched: u64,
    #[serde(default)]
    pub launch_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomProfile {
    pub id: String,
    pub name: String,
    pub user_data_dir: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub startup_url: String,
    #[serde(default)]
    pub extra_args: String,
    #[serde(default)]
    pub proxy_enabled: bool,
    #[serde(default)]
    pub proxy_raw: String,
    #[serde(default)]
    pub plan_override: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub last_launched: u64,
    #[serde(default)]
    pub launch_count: u32,
}

fn default_proxy_source() -> String {
    "list".to_string()
}

fn default_flashproxy_protocol() -> String {
    "http".to_string()
}

fn default_flashproxy_session() -> String {
    "rotating".to_string()
}

fn default_flashproxy_sticky_minutes() -> u32 {
    30
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyConfig {
    #[serde(default = "default_proxy_source")]
    pub source: String,
    #[serde(default)]
    pub default_enabled: bool,
    #[serde(default)]
    pub pool: Vec<String>,
    #[serde(default)]
    pub next_index: usize,
    #[serde(default)]
    pub flashproxy_api_key: String,
    #[serde(default)]
    pub flashproxy_plan_id: String,
    #[serde(default)]
    pub flashproxy_country: String,
    #[serde(default = "default_flashproxy_protocol")]
    pub flashproxy_protocol: String,
    #[serde(default = "default_flashproxy_session")]
    pub flashproxy_session: String,
    #[serde(default = "default_flashproxy_sticky_minutes")]
    pub flashproxy_sticky_minutes: u32,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            source: default_proxy_source(),
            default_enabled: false,
            pool: Vec::new(),
            next_index: 0,
            flashproxy_api_key: String::new(),
            flashproxy_plan_id: String::new(),
            flashproxy_country: String::new(),
            flashproxy_protocol: default_flashproxy_protocol(),
            flashproxy_session: default_flashproxy_session(),
            flashproxy_sticky_minutes: default_flashproxy_sticky_minutes(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default)]
    pub chrome_exe_override: String,
    #[serde(default)]
    pub user_data_dir_override: String,
    #[serde(default)]
    pub minimize_on_launch: bool,
    #[serde(default = "default_view_mode")]
    pub view_mode: String,
    #[serde(default = "default_sort_by")]
    pub sort_by: String,
    #[serde(default)]
    pub split_multi_accounts: bool,
    #[serde(default = "default_scan_threads")]
    pub scan_threads: usize,
    #[serde(default = "default_true")]
    pub auto_submit_appeal: bool,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub sidebar_collapsed: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            chrome_exe_override: String::new(),
            user_data_dir_override: String::new(),
            minimize_on_launch: false,
            view_mode: default_view_mode(),
            sort_by: default_sort_by(),
            split_multi_accounts: false,
            scan_threads: default_scan_threads(),
            auto_submit_appeal: true,
            auto_check_updates: true,
            sidebar_collapsed: false,
        }
    }
}

fn default_mail_api_base() -> String {
    "https://mail.devcurl.me".to_string()
}

fn default_otpcepat_operator() -> String {
    "random".to_string()
}

fn default_otpcepat_tier() -> String {
    "promo".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OtpCepatConfig {
    #[serde(default)]
    pub auto_enabled: bool,
    #[serde(default)]
    pub api_key: String,
    #[serde(default = "default_otpcepat_tier")]
    pub service_tier: String,
    #[serde(default)]
    pub country_id: String,
    #[serde(default)]
    pub country_name: String,
    #[serde(default)]
    pub service_id: String,
    #[serde(default)]
    pub service_name: String,
    #[serde(default = "default_otpcepat_operator")]
    pub operator_id: String,
}

impl Default for OtpCepatConfig {
    fn default() -> Self {
        Self {
            auto_enabled: false,
            api_key: String::new(),
            service_tier: default_otpcepat_tier(),
            country_id: String::new(),
            country_name: String::new(),
            service_id: String::new(),
            service_name: String::new(),
            operator_id: default_otpcepat_operator(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptchaConfig {
    #[serde(default = "default_true")]
    pub auto_solve: bool,
    #[serde(default)]
    pub deepgram_api_key: String,
}

impl Default for CaptchaConfig {
    fn default() -> Self {
        Self {
            auto_solve: true,
            deepgram_api_key: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AccountCredential {
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub totp_secret: String,
    #[serde(default)]
    pub updated_at: u64,
}

impl AccountCredential {
    pub fn format_pipe(&self) -> String {
        let e = self.email.trim();
        let p = self.password.trim();
        let t = self.totp_secret.trim();
        if e.is_empty() && p.is_empty() {
            return String::new();
        }
        if !t.is_empty() {
            format!("{e}|{p}|{t}")
        } else {
            format!("{e}|{p}")
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ForwarderRecord {
    #[serde(default)]
    pub target_email: String,
    /// "configured" | "pending_confirm" | "failed"
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub updated_at: u64,
    #[serde(default)]
    pub last_otp: String,
    #[serde(default)]
    pub last_link: String,
    #[serde(default)]
    pub share_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MailApiConfig {
    #[serde(default = "default_mail_api_base")]
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub default_target_email: String,
}

impl Default for MailApiConfig {
    fn default() -> Self {
        Self {
            base_url: default_mail_api_base(),
            api_key: String::new(),
            default_target_email: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TotpEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub issuer: String,
    pub secret: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PanelState {
    #[serde(default)]
    pub settings: AppSettings,
    #[serde(default)]
    pub groups: Vec<String>,
    #[serde(default)]
    pub profiles: HashMap<String, ProfileMeta>,
    #[serde(default)]
    pub custom_profiles: Vec<CustomProfile>,
    #[serde(default)]
    pub ag_statuses: HashMap<String, AgStatusRecord>,
    #[serde(default)]
    pub account_plans: HashMap<String, String>,
    #[serde(default)]
    pub account_credentials: HashMap<String, AccountCredential>,
    #[serde(default)]
    pub totp_entries: Vec<TotpEntry>,
    #[serde(default)]
    pub forwarders: HashMap<String, ForwarderRecord>,
    #[serde(default)]
    pub mail_api_config: MailApiConfig,
    #[serde(default)]
    pub otpcepat_config: OtpCepatConfig,
    #[serde(default)]
    pub captcha_config: CaptchaConfig,
    #[serde(default)]
    pub proxy_config: ProxyConfig,
}

pub struct StoreState {
    pub path: PathBuf,
    pub data: Mutex<PanelState>,
}

impl StoreState {
    pub fn proxy_profiles_root(&self) -> PathBuf {
        self.path
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .join("proxy_profiles")
    }

    pub fn shadow_proxy_root(&self) -> PathBuf {
        self.path
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .join("shadow_proxy_sessions")
    }
    pub fn init(app: &AppHandle) -> Self {
        let base_dir = app
            .path()
            .app_config_dir()
            .unwrap_or_else(|_| PathBuf::from("."));
        let _ = fs::create_dir_all(&base_dir);
        let path = base_dir.join("panel_state.json");

        let data = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<PanelState>(&raw).ok())
            .unwrap_or_default();

        Self {
            path,
            data: Mutex::new(data),
        }
    }

    pub fn save_locked(&self, state: &PanelState) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Gagal membuat folder config: {e}"))?;
        }
        let content = serde_json::to_string_pretty(state)
            .map_err(|e| format!("Gagal serialisasi state: {e}"))?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, content).map_err(|e| format!("Gagal menulis file sementara: {e}"))?;
        fs::rename(&tmp, &self.path).map_err(|e| format!("Gagal menyimpan state: {e}"))?;
        Ok(())
    }
}
