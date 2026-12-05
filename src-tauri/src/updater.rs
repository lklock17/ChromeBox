use serde::Serialize;
use serde_json::Value;
use std::fs;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const GITHUB_REPO: &str = "lklock17/ChromeBox";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn apply_no_window(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_name: String,
    pub release_notes: String,
    pub release_url: String,
    pub installer_url: Option<String>,
    pub installer_name: Option<String>,
    pub installer_size: u64,
    pub published_at: String,
}

pub fn parse_semver_tuple(v: &str) -> (u64, u64, u64) {
    let trimmed = v.trim().trim_start_matches(['v', 'V']);
    let base = trimmed.split(['-', '+']).next().unwrap_or("");
    let mut nums = [0u64; 3];
    for (i, part) in base.split('.').take(3).enumerate() {
        nums[i] = part.trim().parse::<u64>().unwrap_or(0);
    }
    (nums[0], nums[1], nums[2])
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    parse_semver_tuple(latest) > parse_semver_tuple(current)
}

pub fn parse_github_release_json(
    raw_json: &str,
    current_version: &str,
) -> Result<UpdateCheckResult, String> {
    let json: Value = serde_json::from_str(raw_json)
        .map_err(|e| format!("Format respons GitHub Releases tidak valid: {e}"))?;

    let tag_name = json
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if tag_name.is_empty() {
        let msg = json
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Tag rilis GitHub tidak ditemukan");
        return Err(msg.to_string());
    }

    let latest_version = tag_name.trim_start_matches(['v', 'V']).to_string();
    let has_update = is_newer_version(current_version, &latest_version);

    let release_name = json
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(tag_name)
        .trim()
        .to_string();

    let release_notes = json
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    let release_url = json
        .get("html_url")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("https://github.com/{GITHUB_REPO}/releases/tag/{tag_name}"));

    let published_at = json
        .get("published_at")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let mut primary_asset: Option<(String, String, u64)> = None;
    let mut secondary_asset: Option<(String, String, u64)> = None;

    if let Some(assets) = json.get("assets").and_then(Value::as_array) {
        for asset in assets {
            let name = asset
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let dl_url = asset
                .get("browser_download_url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let size = asset.get("size").and_then(Value::as_u64).unwrap_or(0);
            if name.is_empty() || dl_url.is_empty() {
                continue;
            }
            let lc = name.to_lowercase();
            #[cfg(windows)]
            {
                if lc.ends_with("-setup.exe") || lc.ends_with(".exe") {
                    if primary_asset.is_none() || lc.ends_with("-setup.exe") {
                        primary_asset = Some((dl_url.to_string(), name.to_string(), size));
                    }
                } else if lc.ends_with(".msi") && secondary_asset.is_none() {
                    secondary_asset = Some((dl_url.to_string(), name.to_string(), size));
                }
            }
            #[cfg(not(windows))]
            {
                if lc.ends_with(".appimage") {
                    if primary_asset.is_none() {
                        primary_asset = Some((dl_url.to_string(), name.to_string(), size));
                    }
                } else if lc.ends_with(".deb") && secondary_asset.is_none() {
                    secondary_asset = Some((dl_url.to_string(), name.to_string(), size));
                }
            }
        }
    }

    let (installer_url, installer_name, installer_size) = match primary_asset.or(secondary_asset) {
        Some((u, n, s)) => (Some(u), Some(n), s),
        None => (None, None, 0),
    };

    Ok(UpdateCheckResult {
        current_version: current_version.trim_start_matches(['v', 'V']).to_string(),
        latest_version,
        has_update,
        release_name,
        release_notes,
        release_url,
        installer_url,
        installer_name,
        installer_size,
        published_at,
    })
}

#[cfg(windows)]
fn curl_exe_path() -> &'static str {
    let sys_curl = Path::new(r"C:\Windows\System32\curl.exe");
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

pub fn check_latest_release() -> Result<UpdateCheckResult, String> {
    let api_url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases/latest");
    let ua = format!("ChromeBox/{CURRENT_VERSION}");

    let mut cmd = Command::new(curl_exe_path());
    apply_no_window(&mut cmd).args([
        "-fsSL",
        "--max-time",
        "15",
        "-H",
        "Accept: application/vnd.github+json",
        "-H",
        &format!("User-Agent: {ua}"),
        &api_url,
    ]);
    let output = cmd
        .output()
        .map_err(|e| format!("Gagal menjalankan curl untuk cek update: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("Gagal mengecek update ke GitHub (kode {:?})", output.status.code())
        } else {
            format!("Gagal mengecek update ke GitHub: {stderr}")
        });
    }

    let body = String::from_utf8_lossy(&output.stdout);
    parse_github_release_json(&body, CURRENT_VERSION)
}

pub fn download_installer_to_temp(
    installer_url: &str,
    installer_name: &str,
) -> Result<PathBuf, String> {
    let url_clean = installer_url.trim();
    let allowed_prefix = url_clean
        .starts_with(&format!("https://github.com/{GITHUB_REPO}/releases/download/"))
        || url_clean.starts_with("https://objects.githubusercontent.com/");
    if !allowed_prefix {
        return Err("URL installer tidak valid atau bukan dari repositori resmi ChromeBox.".to_string());
    }

    let file_name = Path::new(installer_name.trim())
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let lc = file_name.to_lowercase();
    #[cfg(windows)]
    let valid_ext = lc.ends_with(".exe") || lc.ends_with(".msi");
    #[cfg(not(windows))]
    let valid_ext = lc.ends_with(".appimage") || lc.ends_with(".deb");
    if file_name.is_empty() || !valid_ext {
        return Err("Nama file installer tidak valid.".to_string());
    }

    let update_dir = std::env::temp_dir().join("ChromeBox-Updates");
    fs::create_dir_all(&update_dir)
        .map_err(|e| format!("Gagal membuat folder update sementara: {e}"))?;
    let dest = update_dir.join(&file_name);
    let _ = fs::remove_file(&dest);

    let ua = format!("ChromeBox/{CURRENT_VERSION}");
    let dest_str = dest.to_string_lossy().to_string();
    let mut cmd = Command::new(curl_exe_path());
    apply_no_window(&mut cmd).args([
        "-fSL",
        "--max-time",
        "180",
        "-H",
        &format!("User-Agent: {ua}"),
        "-o",
        &dest_str,
        url_clean,
    ]);
    let output = cmd
        .output()
        .map_err(|e| format!("Gagal mengunduh installer: {e}"))?;

    if !output.status.success() {
        let _ = fs::remove_file(&dest);
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "Gagal mengunduh installer dari GitHub.".to_string()
        } else {
            format!("Gagal mengunduh installer: {stderr}")
        });
    }

    let meta = fs::metadata(&dest)
        .map_err(|e| format!("File installer hasil unduhan tidak ditemukan: {e}"))?;
    if meta.len() < 100 * 1024 {
        let _ = fs::remove_file(&dest);
        return Err("File installer hasil unduhan terlalu kecil / rusak.".to_string());
    }

    Ok(dest)
}

#[cfg(windows)]
pub fn launch_installer(path: &Path) -> Result<(), String> {
    if !path.is_file() {
        return Err("File installer tidak ditemukan.".to_string());
    }
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();

    if ext == "msi" {
        Command::new("msiexec.exe")
            .arg("/i")
            .arg(path)
            .arg("/passive")
            .spawn()
            .map_err(|e| format!("Gagal menjalankan installer MSI: {e}"))?;
    } else {
        Command::new(path)
            .args(["/P", "/UPDATE", "/R"])
            .spawn()
            .map_err(|e| format!("Gagal menjalankan installer EXE: {e}"))?;
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn launch_installer(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    if !path.is_file() {
        return Err("File installer tidak ditemukan.".to_string());
    }
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();

    if ext == "appimage" {
        if let Ok(meta) = fs::metadata(path) {
            let mut perms = meta.permissions();
            perms.set_mode(perms.mode() | 0o755);
            let _ = fs::set_permissions(path, perms);
        }
        Command::new(path)
            .spawn()
            .map_err(|e| format!("Gagal menjalankan AppImage: {e}"))?;
    } else {
        Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(|e| format!("Gagal membuka paket installer: {e}"))?;
    }
    Ok(())
}

pub fn open_external_url(url: &str) -> Result<(), String> {
    let clean = url.trim();
    if !(clean.starts_with("https://") || clean.starts_with("http://")) {
        return Err("URL tidak valid.".to_string());
    }
    #[cfg(windows)]
    {
        Command::new("cmd.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/C", "start", "", clean])
            .spawn()
            .map_err(|e| format!("Gagal membuka browser: {e}"))?;
    }
    #[cfg(not(windows))]
    {
        Command::new("xdg-open")
            .arg(clean)
            .spawn()
            .map_err(|e| format!("Gagal membuka browser: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_newer_version() {
        assert!(is_newer_version("1.0.0", "v1.1.0"));
        assert!(is_newer_version("1.0.9", "1.0.10"));
        assert!(is_newer_version("1.0.0", "2.0.0"));
        assert!(!is_newer_version("1.1.0", "1.1.0"));
        assert!(!is_newer_version("1.1.0", "v1.1.0"));
        assert!(!is_newer_version("2.0.0", "1.9.9"));
    }

    #[test]
    fn test_parse_github_release_json() {
        let sample = r#"{
            "tag_name": "v1.1.0",
            "name": "ChromeBox v1.1.0",
            "body": "Perbaikan hapus profil & auto update",
            "html_url": "https://github.com/lklock17/ChromeBox/releases/tag/v1.1.0",
            "published_at": "2026-12-05T04:00:00Z",
            "assets": [
                {
                    "name": "ChromeBox_1.1.0_x64_en-US.msi",
                    "size": 3400000,
                    "browser_download_url": "https://github.com/lklock17/ChromeBox/releases/download/v1.1.0/ChromeBox_1.1.0_x64_en-US.msi"
                },
                {
                    "name": "ChromeBox_1.1.0_x64-setup.exe",
                    "size": 2200000,
                    "browser_download_url": "https://github.com/lklock17/ChromeBox/releases/download/v1.1.0/ChromeBox_1.1.0_x64-setup.exe"
                },
                {
                    "name": "ChromeBox_1.1.0_amd64.AppImage",
                    "size": 75000000,
                    "browser_download_url": "https://github.com/lklock17/ChromeBox/releases/download/v1.1.0/ChromeBox_1.1.0_amd64.AppImage"
                }
            ]
        }"#;

        let res = parse_github_release_json(sample, "1.0.0").expect("should parse release json");
        assert!(res.has_update);
        assert_eq!(res.current_version, "1.0.0");
        assert_eq!(res.latest_version, "1.1.0");
        #[cfg(windows)]
        {
            assert_eq!(
                res.installer_name.as_deref(),
                Some("ChromeBox_1.1.0_x64-setup.exe")
            );
            assert_eq!(res.installer_size, 2_200_000);
        }
        #[cfg(not(windows))]
        {
            assert_eq!(
                res.installer_name.as_deref(),
                Some("ChromeBox_1.1.0_amd64.AppImage")
            );
            assert_eq!(res.installer_size, 75_000_000);
        }

        let same = parse_github_release_json(sample, "1.1.0").expect("should parse release json");
        assert!(!same.has_update);
    }
}
