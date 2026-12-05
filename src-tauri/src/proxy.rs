use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn apply_no_window(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}
const FLASHPROXY_BASE_URL: &str = "https://www.flashproxy.com";
const MAX_HTTP_HEADER_BYTES: usize = 32 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyScheme {
    Http,
    Https,
    Socks5,
}

impl ProxyScheme {
    #[allow(dead_code)]
    pub fn as_str(&self) -> &'static str {
        match self {
            ProxyScheme::Http => "http",
            ProxyScheme::Https => "https",
            ProxyScheme::Socks5 => "socks5",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedProxy {
    pub scheme: ProxyScheme,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
    pub raw: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyListParseError {
    pub line_number: usize,
    pub line: String,
    pub error: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyListParseSummary {
    pub valid_lines: Vec<String>,
    pub parsed: Vec<ParsedProxy>,
    pub errors: Vec<ProxyListParseError>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyTestResult {
    pub ok: bool,
    pub ip: String,
    pub country: String,
    pub country_code: String,
    pub city: String,
    pub isp: String,
    pub latency_ms: u64,
    pub masked_proxy: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlashProxyPlan {
    pub plan_id: String,
    pub product: String,
    pub name: String,
    pub status: String,
    pub expires_at: String,
    pub used_bytes: u64,
    pub max_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlashProxyOverview {
    pub permissions: Vec<String>,
    pub balance_usd: f64,
    pub currency: String,
    pub plans: Vec<FlashProxyPlan>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlashProxyCountry {
    pub code: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlashProxyLocations {
    pub plan_id: String,
    pub product: String,
    pub any_country: bool,
    pub countries: Vec<FlashProxyCountry>,
}

fn clean_proxy_line(input: &str) -> String {
    input
        .trim()
        .trim_matches(|c| matches!(c, '\u{feff}' | '\u{200b}' | '\u{200c}' | '\u{200d}'))
        .trim()
        .to_string()
}

fn strip_ipv6_brackets(host: &str) -> String {
    let trimmed = host.trim();
    if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() > 2 {
        trimmed[1..trimmed.len() - 1].to_string()
    } else {
        trimmed.to_string()
    }
}

fn parse_host_port(hp: &str) -> Result<(String, u16), String> {
    let s = hp.trim();
    if s.is_empty() {
        return Err("Host proxy kosong".to_string());
    }
    if let Some(rest) = s.strip_prefix('[') {
        let Some(end_bracket) = rest.find(']') else {
            return Err("Format alamat IPv6 proxy tidak valid".to_string());
        };
        let host = rest[..end_bracket].trim();
        let after = rest[end_bracket + 1..].trim();
        let Some(port_str) = after.strip_prefix(':') else {
            return Err("Port proxy IPv6 wajib diisi".to_string());
        };
        let port = parse_valid_port(port_str)?;
        if host.is_empty() {
            return Err("Host IPv6 proxy kosong".to_string());
        }
        return Ok((host.to_string(), port));
    }

    let Some(colon_pos) = s.rfind(':') else {
        return Err("Format host:port proxy tidak memiliki port".to_string());
    };
    let host = s[..colon_pos].trim();
    let port_str = s[colon_pos + 1..].trim();
    if host.is_empty() || host.chars().any(char::is_whitespace) {
        return Err("Host proxy tidak valid".to_string());
    }
    let port = parse_valid_port(port_str)?;
    Ok((host.to_string(), port))
}

fn parse_valid_port(raw: &str) -> Result<u16, String> {
    let trimmed = raw.trim();
    let port: u16 = trimmed
        .parse()
        .map_err(|_| format!("Port proxy tidak valid: '{trimmed}'"))?;
    if port == 0 {
        return Err("Port proxy tidak boleh 0".to_string());
    }
    Ok(port)
}

fn parse_user_pass(raw: &str) -> (Option<String>, Option<String>) {
    let clean = raw.trim();
    if clean.is_empty() {
        return (None, None);
    }
    if let Some((u, p)) = clean.split_once(':') {
        let user = if u.is_empty() {
            None
        } else {
            Some(u.to_string())
        };
        let pass = if p.is_empty() && user.is_none() {
            None
        } else {
            Some(p.to_string())
        };
        (user, pass)
    } else {
        (Some(clean.to_string()), Some(String::new()))
    }
}

fn parse_host_port_user_pass(rest: &str) -> Result<(String, u16, Option<String>, Option<String>), String> {
    if let Some(stripped) = rest.strip_prefix('[') {
        let Some(end_bracket) = stripped.find(']') else {
            return Err("Format IPv6 proxy tidak valid".to_string());
        };
        let host = stripped[..end_bracket].trim();
        if host.is_empty() {
            return Err("Host IPv6 proxy kosong".to_string());
        }
        let after = stripped[end_bracket + 1..].trim();
        let Some(after_colon) = after.strip_prefix(':') else {
            return Err("Port proxy IPv6 wajib diisi".to_string());
        };
        let parts: Vec<&str> = after_colon.splitn(3, ':').collect();
        let port = parse_valid_port(parts[0])?;
        if parts.len() == 1 {
            return Ok((host.to_string(), port, None, None));
        }
        if parts.len() == 3 {
            let user = (!parts[1].is_empty()).then(|| parts[1].to_string());
            let pass = user.as_ref().map(|_| parts[2].to_string());
            return Ok((host.to_string(), port, user, pass));
        }
        return Err("Format IPv6 proxy tidak lengkap (gunakan [host]:port atau [host]:port:user:pass)".to_string());
    }

    let parts: Vec<&str> = rest.splitn(4, ':').collect();
    match parts.len() {
        2 => {
            let host = parts[0].trim();
            if host.is_empty() || host.chars().any(char::is_whitespace) {
                return Err("Host proxy tidak valid".to_string());
            }
            let port = parse_valid_port(parts[1])?;
            Ok((host.to_string(), port, None, None))
        }
        4 => {
            let host = parts[0].trim();
            if host.is_empty() || host.chars().any(char::is_whitespace) {
                return Err("Host proxy tidak valid".to_string());
            }
            let port = parse_valid_port(parts[1])?;
            let user = (!parts[2].is_empty()).then(|| parts[2].to_string());
            let pass = user.as_ref().map(|_| parts[3].to_string());
            Ok((host.to_string(), port, user, pass))
        }
        _ => Err("Format proxy tidak dikenali. Gunakan host:port, host:port:user:pass, atau user:pass@host:port".to_string()),
    }
}

pub fn parse_proxy_line(input: &str) -> Result<ParsedProxy, String> {
    let raw = clean_proxy_line(input);
    if raw.is_empty() {
        return Err("Baris proxy kosong".to_string());
    }
    if raw.starts_with('#') {
        return Err("Baris komentar dilewati".to_string());
    }

    let (scheme, remainder) = if let Some((sch_raw, rem)) = raw.split_once("://") {
        let sch = match sch_raw.trim().to_ascii_lowercase().as_str() {
            "http" => ProxyScheme::Http,
            "https" => ProxyScheme::Https,
            "socks5" | "socks5h" | "socks" => ProxyScheme::Socks5,
            "socks4" => {
                return Err("Protokol socks4 tidak didukung; gunakan http, https, atau socks5".to_string())
            }
            other => return Err(format!("Skema proxy tidak didukung: {other}")),
        };
        (sch, rem.trim().trim_end_matches('/'))
    } else {
        (ProxyScheme::Http, raw.as_str())
    };

    if remainder.is_empty() {
        return Err("Alamat proxy kosong".to_string());
    }

    let (host, port, username, password) = if let Some((left, right)) = remainder.rsplit_once('@') {
        // Distinguish user:pass@host:port (standard) vs host:port@user:pass
        let right_clean = right.trim();
        let left_clean = left.trim();

        let right_has_valid_port = parse_host_port(right_clean).is_ok();
        let left_has_valid_port = parse_host_port(left_clean).is_ok();

        if right_has_valid_port {
            let (h, p) = parse_host_port(right_clean)?;
            let (u, pw) = parse_user_pass(left_clean);
            (h, p, u, pw)
        } else if left_has_valid_port {
            let (h, p) = parse_host_port(left_clean)?;
            let (u, pw) = parse_user_pass(right_clean);
            (h, p, u, pw)
        } else {
            return Err("Format proxy dengan '@' harus berupa user:pass@host:port atau host:port@user:pass".to_string());
        }
    } else {
        parse_host_port_user_pass(remainder)?
    };

    Ok(ParsedProxy {
        scheme,
        host: strip_ipv6_brackets(&host),
        port,
        username,
        password,
        raw,
    })
}

pub fn parse_proxy_list(raw_text: &str) -> ProxyListParseSummary {
    let mut valid_lines = Vec::new();
    let mut parsed = Vec::new();
    let mut errors = Vec::new();

    for (idx, line) in raw_text.lines().enumerate() {
        let cleaned = clean_proxy_line(line);
        if cleaned.is_empty() || cleaned.starts_with('#') {
            continue;
        }
        match parse_proxy_line(&cleaned) {
            Ok(p) => {
                valid_lines.push(p.raw.clone());
                parsed.push(p);
            }
            Err(err) => {
                errors.push(ProxyListParseError {
                    line_number: idx + 1,
                    line: cleaned,
                    error: err,
                });
            }
        }
    }

    ProxyListParseSummary {
        valid_lines,
        parsed,
        errors,
    }
}

fn extract_country_hint(username: &str) -> Option<String> {
    let upper = username.to_ascii_uppercase();
    for marker in ["-COUNTRY-", "_COUNTRY_"] {
        if let Some(pos) = upper.find(marker) {
            let tail = &upper[pos + marker.len()..];
            let code: String = tail
                .chars()
                .take_while(|c| c.is_ascii_alphabetic())
                .take(4)
                .collect();
            if code.len() >= 2 && code.len() <= 3 {
                return Some(code);
            }
        }
    }
    None
}

impl ParsedProxy {
    #[allow(dead_code)]
    pub fn canonical_key(&self) -> String {
        format!(
            "{}://{}:{}@{}#{}",
            self.scheme.as_str(),
            self.host.to_ascii_lowercase(),
            self.port,
            self.username.as_deref().unwrap_or(""),
            self.password.as_deref().unwrap_or("")
        )
    }

    pub fn curl_proxy_url(&self) -> String {
        let host_fmt = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        let scheme = match self.scheme {
            ProxyScheme::Http => "http",
            ProxyScheme::Https => "https",
            ProxyScheme::Socks5 => "socks5h",
        };
        format!("{scheme}://{host_fmt}:{}", self.port)
    }

    pub fn masked_label(&self) -> String {
        let base = format!("{}:{}", self.host, self.port);
        let country = self
            .username
            .as_deref()
            .and_then(extract_country_hint)
            .map(|c| format!(" ({c})"))
            .unwrap_or_default();
        let proto = if self.scheme == ProxyScheme::Socks5 {
            " [SOCKS5]"
        } else {
            ""
        };
        format!("{base}{country}{proto}")
    }

    pub fn basic_auth_header_value(&self) -> Option<String> {
        let user = self.username.as_deref()?;
        let pass = self.password.as_deref().unwrap_or("");
        let encoded = STANDARD.encode(format!("{user}:{pass}").as_bytes());
        Some(format!("Basic {encoded}"))
    }
}

/* ---------------- Built-in Local Authenticating Proxy Relay ---------------- */

#[derive(Debug, Clone)]
enum RelayTarget {
    Proxy(ParsedProxy),
    Direct,
}

pub struct ProxyRelayManager {
    relays: Mutex<HashMap<String, (u16, Arc<RwLock<RelayTarget>>)>>,
    attached_profiles: Mutex<HashSet<String>>,
}

impl ProxyRelayManager {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            relays: Mutex::new(HashMap::new()),
            attached_profiles: Mutex::new(HashSet::new()),
        })
    }

    pub fn active_relay_count(&self) -> usize {
        self.relays.lock().map(|m| m.len()).unwrap_or(0)
    }

    pub fn ensure_profile_relay(
        &self,
        profile_key: &str,
        proxy: &ParsedProxy,
    ) -> Result<u16, String> {
        {
            let map = self
                .relays
                .lock()
                .map_err(|_| "Gagal mengunci manager relay proxy".to_string())?;
            if let Some((port, shared)) = map.get(profile_key) {
                let mut guard = shared
                    .write()
                    .map_err(|_| "Gagal memperbarui upstream relay proxy".to_string())?;
                *guard = RelayTarget::Proxy(proxy.clone());
                return Ok(*port);
            }
        }

        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("Gagal membuka port relay proxy lokal: {e}"))?;
        let local_port = listener
            .local_addr()
            .map_err(|e| format!("Gagal membaca port relay proxy lokal: {e}"))?
            .port();

        let shared_upstream = Arc::new(RwLock::new(RelayTarget::Proxy(proxy.clone())));
        let reader_ref = Arc::clone(&shared_upstream);
        thread::spawn(move || {
            for incoming in listener.incoming() {
                if let Ok(stream) = incoming {
                    let target_mode = match reader_ref.read() {
                        Ok(g) => g.clone(),
                        Err(_) => continue,
                    };
                    thread::spawn(move || {
                        let _ = handle_client_connection(stream, target_mode);
                    });
                }
            }
        });

        let mut map = self
            .relays
            .lock()
            .map_err(|_| "Gagal menyimpan port relay proxy lokal".to_string())?;
        map.insert(profile_key.to_string(), (local_port, shared_upstream));
        Ok(local_port)
    }

    pub fn update_profile_relay_if_running(&self, profile_key: &str, proxy: &ParsedProxy) {
        if let Ok(map) = self.relays.lock() {
            if let Some((_, shared)) = map.get(profile_key) {
                if let Ok(mut guard) = shared.write() {
                    *guard = RelayTarget::Proxy(proxy.clone());
                }
            }
        }
    }

    pub fn set_profile_relay_direct_if_running(&self, profile_key: &str) {
        if let Ok(map) = self.relays.lock() {
            if let Some((_, shared)) = map.get(profile_key) {
                if let Ok(mut guard) = shared.write() {
                    *guard = RelayTarget::Direct;
                }
            }
        }
    }

    pub fn mark_profile_attached(&self, profile_key: &str) {
        if let Ok(mut set) = self.attached_profiles.lock() {
            set.insert(profile_key.to_string());
        }
    }

    pub fn is_profile_attached(&self, profile_key: &str) -> bool {
        self.attached_profiles
            .lock()
            .map(|set| set.contains(profile_key))
            .unwrap_or(false)
    }

    pub fn clear_attached_standard_profiles(&self) {
        if let Ok(mut set) = self.attached_profiles.lock() {
            set.retain(|k| !k.starts_with("standard::"));
        }
    }

    #[allow(dead_code)]
    pub fn ensure_relay(&self, proxy: &ParsedProxy) -> Result<u16, String> {
        self.ensure_profile_relay(&proxy.canonical_key(), proxy)
    }
}

fn find_header_end(buf: &[u8]) -> Option<(usize, usize)> {
    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
        return Some((pos, 4));
    }
    if let Some(pos) = buf.windows(2).position(|w| w == b"\n\n") {
        return Some((pos, 2));
    }
    None
}

fn read_http_head(stream: &mut TcpStream) -> Result<(Vec<u8>, Vec<u8>), String> {
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    while buf.len() < MAX_HTTP_HEADER_BYTES {
        let n = stream
            .read(&mut chunk)
            .map_err(|e| format!("Gagal membaca request proxy: {e}"))?;
        if n == 0 {
            return Err("Koneksi ditutup sebelum header lengkap".to_string());
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some((end_idx, sep_len)) = find_header_end(&buf) {
            let head = buf[..end_idx].to_vec();
            let rest = buf[end_idx + sep_len..].to_vec();
            return Ok((head, rest));
        }
    }
    Err("Header HTTP terlalu besar".to_string())
}

fn connect_with_timeout(host: &str, port: u16, timeout: Duration) -> Result<TcpStream, String> {
    let clean_host = strip_ipv6_brackets(host);
    let addrs: Vec<SocketAddr> = (clean_host.as_str(), port)
        .to_socket_addrs()
        .map_err(|e| format!("Gagal resolve host proxy {clean_host}:{port}: {e}"))?
        .collect();
    let mut last_err = String::new();
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(s) => {
                let _ = s.set_nodelay(true);
                return Ok(s);
            }
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(format!(
        "Gagal terhubung ke proxy {clean_host}:{port}: {last_err}"
    ))
}

fn send_http_error(client: &mut TcpStream, status: &str, msg: &str) {
    let body = format!("{status}\r\n{msg}\r\n");
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = client.write_all(resp.as_bytes());
    let _ = client.flush();
}

fn parse_http_status_code(head_bytes: &[u8]) -> Option<u16> {
    let head = String::from_utf8_lossy(head_bytes);
    let first_line = head.lines().next()?;
    let mut parts = first_line.split_whitespace();
    let _proto = parts.next()?;
    parts.next()?.parse::<u16>().ok()
}

fn pipe_bidirectional(mut client: TcpStream, mut server: TcpStream) {
    let Ok(mut client_r) = client.try_clone() else {
        return;
    };
    let Ok(mut server_w) = server.try_clone() else {
        return;
    };

    let t = thread::spawn(move || {
        let mut buf = [0u8; 16384];
        loop {
            match server.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if client.write_all(&buf[..n]).is_err() {
                        break;
                    }
                }
            }
        }
        let _ = client.shutdown(Shutdown::Write);
    });

    let mut buf = [0u8; 16384];
    loop {
        match client_r.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if server_w.write_all(&buf[..n]).is_err() {
                    break;
                }
            }
        }
    }
    let _ = server_w.shutdown(Shutdown::Write);
    let _ = t.join();
}

fn connect_via_socks5(upstream: &ParsedProxy, target_host: &str, target_port: u16) -> Result<TcpStream, String> {
    let mut s = connect_with_timeout(&upstream.host, upstream.port, Duration::from_secs(15))?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(15)));

    let has_auth = upstream.username.is_some();
    if has_auth {
        s.write_all(&[0x05, 0x02, 0x00, 0x02])
            .map_err(|e| format!("SOCKS5 greeting gagal: {e}"))?;
    } else {
        s.write_all(&[0x05, 0x01, 0x00])
            .map_err(|e| format!("SOCKS5 greeting gagal: {e}"))?;
    }

    let mut choice = [0u8; 2];
    s.read_exact(&mut choice)
        .map_err(|e| format!("SOCKS5 greeting reply gagal: {e}"))?;
    if choice[0] != 0x05 {
        return Err("Server upstream bukan SOCKS5".to_string());
    }

    match choice[1] {
        0x00 => {}
        0x02 => {
            let user = upstream.username.as_deref().unwrap_or("");
            let pass = upstream.password.as_deref().unwrap_or("");
            if user.len() > 255 || pass.len() > 255 {
                return Err("Username/password SOCKS5 terlalu panjang".to_string());
            }
            let mut auth_req = Vec::with_capacity(3 + user.len() + pass.len());
            auth_req.push(0x01);
            auth_req.push(user.len() as u8);
            auth_req.extend_from_slice(user.as_bytes());
            auth_req.push(pass.len() as u8);
            auth_req.extend_from_slice(pass.as_bytes());
            s.write_all(&auth_req)
                .map_err(|e| format!("SOCKS5 auth write gagal: {e}"))?;
            let mut auth_resp = [0u8; 2];
            s.read_exact(&mut auth_resp)
                .map_err(|e| format!("SOCKS5 auth reply gagal: {e}"))?;
            if auth_resp[1] != 0x00 {
                return Err("Autentikasi username/password SOCKS5 ditolak".to_string());
            }
        }
        _ => return Err("Metode autentikasi SOCKS5 tidak didukung".to_string()),
    }

    let clean_target = strip_ipv6_brackets(target_host);
    let mut req = Vec::with_capacity(16 + clean_target.len());
    req.extend_from_slice(&[0x05, 0x01, 0x00]); // VER=5, CMD=CONNECT, RSV=0
    if let Ok(ip) = clean_target.parse::<IpAddr>() {
        match ip {
            IpAddr::V4(v4) => {
                req.push(0x01);
                req.extend_from_slice(&v4.octets());
            }
            IpAddr::V6(v6) => {
                req.push(0x04);
                req.extend_from_slice(&v6.octets());
            }
        }
    } else {
        if clean_target.is_empty() || clean_target.len() > 255 {
            return Err("Nama host target SOCKS5 tidak valid".to_string());
        }
        req.push(0x03);
        req.push(clean_target.len() as u8);
        req.extend_from_slice(clean_target.as_bytes());
    }
    req.extend_from_slice(&target_port.to_be_bytes());
    s.write_all(&req)
        .map_err(|e| format!("SOCKS5 CONNECT gagal: {e}"))?;

    let mut hdr = [0u8; 4];
    s.read_exact(&mut hdr)
        .map_err(|e| format!("SOCKS5 CONNECT reply gagal: {e}"))?;
    if hdr[0] != 0x05 || hdr[1] != 0x00 {
        return Err(format!("SOCKS5 CONNECT ditolak dengan kode 0x{:02X}", hdr[1]));
    }

    // Consume variable-length BND.ADDR + 2-byte port cleanly
    match hdr[3] {
        0x01 => {
            let mut rest = [0u8; 6];
            s.read_exact(&mut rest)
                .map_err(|e| format!("SOCKS5 reply IPv4 terpotong: {e}"))?;
        }
        0x03 => {
            let mut len_buf = [0u8; 1];
            s.read_exact(&mut len_buf)
                .map_err(|e| format!("SOCKS5 reply domain len gagal: {e}"))?;
            let mut rest = vec![0u8; len_buf[0] as usize + 2];
            s.read_exact(&mut rest)
                .map_err(|e| format!("SOCKS5 reply domain terpotong: {e}"))?;
        }
        0x04 => {
            let mut rest = [0u8; 18];
            s.read_exact(&mut rest)
                .map_err(|e| format!("SOCKS5 reply IPv6 terpotong: {e}"))?;
        }
        other => return Err(format!("SOCKS5 ATYP tidak dikenal: 0x{other:02X}")),
    }

    Ok(s)
}

fn split_connect_target(target: &str) -> Result<(String, u16), String> {
    if let Ok((h, p)) = parse_host_port(target) {
        Ok((h, p))
    } else if !target.trim().is_empty() && !target.contains(':') {
        Ok((target.trim().to_string(), 443))
    } else {
        Err(format!("Target CONNECT tidak valid: {target}"))
    }
}

fn extract_http_target_and_origin_path(
    target: &str,
    headers: &[String],
) -> Result<(String, u16, String), String> {
    let origin_path;
    let host_port_str;

    if let Some(after_scheme) = target
        .strip_prefix("http://")
        .or_else(|| target.strip_prefix("https://"))
    {
        if let Some(slash) = after_scheme.find('/') {
            host_port_str = after_scheme[..slash].to_string();
            origin_path = after_scheme[slash..].to_string();
        } else {
            host_port_str = after_scheme.to_string();
            origin_path = "/".to_string();
        }
    } else {
        origin_path = if target.is_empty() {
            "/".to_string()
        } else {
            target.to_string()
        };
        host_port_str = headers
            .iter()
            .find_map(|h| {
                let (k, v) = h.split_once(':')?;
                k.trim().eq_ignore_ascii_case("host").then(|| v.trim().to_string())
            })
            .unwrap_or_default();
    }

    if let Ok((h, p)) = parse_host_port(&host_port_str) {
        Ok((h, p, origin_path))
    } else {
        let clean = strip_ipv6_brackets(&host_port_str);
        if clean.is_empty() {
            return Err("Host HTTP target kosong".to_string());
        }
        Ok((clean, 80, origin_path))
    }
}

fn handle_client_connection(mut client: TcpStream, target_mode: RelayTarget) -> Result<(), String> {
    let _ = client.set_nodelay(true);
    let _ = client.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = client.set_write_timeout(Some(Duration::from_secs(15)));

    let (head_bytes, leftover) = match read_http_head(&mut client) {
        Ok(res) => res,
        Err(e) => {
            send_http_error(&mut client, "400 Bad Request", &e);
            return Err(e);
        }
    };

    let head_str = String::from_utf8_lossy(&head_bytes);
    let mut lines = head_str.lines();
    let Some(req_line) = lines.next() else {
        send_http_error(&mut client, "400 Bad Request", "Empty request line");
        return Err("Empty request line".to_string());
    };

    let mut req_parts = req_line.split_whitespace();
    let method = req_parts.next().unwrap_or("");
    let target = req_parts.next().unwrap_or("");
    let version = req_parts.next().unwrap_or("HTTP/1.1");
    if method.is_empty() || target.is_empty() {
        send_http_error(&mut client, "400 Bad Request", "Malformed request line");
        return Err("Malformed request line".to_string());
    }

    let raw_headers: Vec<String> = lines.map(|l| l.trim_end_matches('\r').to_string()).collect();

    if method.eq_ignore_ascii_case("CONNECT") {
        let mut server = match &target_mode {
            RelayTarget::Direct => {
                let (target_host, target_port) = split_connect_target(target)?;
                let s = match connect_with_timeout(&target_host, target_port, Duration::from_secs(15))
                {
                    Ok(s) => s,
                    Err(e) => {
                        send_http_error(&mut client, "502 Bad Gateway", &e);
                        return Err(e);
                    }
                };
                client
                    .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                    .map_err(|e| e.to_string())?;
                s
            }
            RelayTarget::Proxy(upstream) => match upstream.scheme {
                ProxyScheme::Http | ProxyScheme::Https => {
                    let mut s = match connect_with_timeout(
                        &upstream.host,
                        upstream.port,
                        Duration::from_secs(15),
                    ) {
                        Ok(s) => s,
                        Err(e) => {
                            send_http_error(&mut client, "502 Bad Gateway", &e);
                            return Err(e);
                        }
                    };
                    let _ = s.set_read_timeout(Some(Duration::from_secs(15)));
                    let _ = s.set_write_timeout(Some(Duration::from_secs(15)));

                    let mut out = format!(
                        "CONNECT {target} HTTP/1.1\r\nHost: {target}\r\nProxy-Connection: Keep-Alive\r\n"
                    );
                    if let Some(auth) = upstream.basic_auth_header_value() {
                        out.push_str(&format!("Proxy-Authorization: {auth}\r\n"));
                    }
                    out.push_str("\r\n");

                    if let Err(e) = s.write_all(out.as_bytes()) {
                        send_http_error(&mut client, "502 Bad Gateway", &e.to_string());
                        return Err(e.to_string());
                    }

                    let (up_head, up_rest) = match read_http_head(&mut s) {
                        Ok(r) => r,
                        Err(e) => {
                            send_http_error(&mut client, "502 Bad Gateway", &e);
                            return Err(e);
                        }
                    };
                    let code = parse_http_status_code(&up_head).unwrap_or(502);
                    if !(200..300).contains(&code) {
                        send_http_error(
                            &mut client,
                            "502 Bad Gateway",
                            &format!("Upstream CONNECT returned HTTP {code}"),
                        );
                        return Err(format!("Upstream CONNECT returned HTTP {code}"));
                    }

                    client
                        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                        .map_err(|e| e.to_string())?;
                    if !up_rest.is_empty() {
                        let _ = client.write_all(&up_rest);
                    }
                    s
                }
                ProxyScheme::Socks5 => {
                    let (target_host, target_port) = split_connect_target(target)?;
                    let s = match connect_via_socks5(upstream, &target_host, target_port) {
                        Ok(s) => s,
                        Err(e) => {
                            send_http_error(&mut client, "502 Bad Gateway", &e);
                            return Err(e);
                        }
                    };
                    client
                        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                        .map_err(|e| e.to_string())?;
                    s
                }
            },
        };

        if !leftover.is_empty() {
            let _ = server.write_all(&leftover);
        }
        let _ = client.set_read_timeout(None);
        let _ = client.set_write_timeout(None);
        let _ = server.set_read_timeout(None);
        let _ = server.set_write_timeout(None);
        pipe_bidirectional(client, server);
        return Ok(());
    }

    // Plain HTTP request forwarding
    let mut server = match &target_mode {
        RelayTarget::Direct => {
            let (host, port, origin_path) =
                extract_http_target_and_origin_path(target, &raw_headers)?;
            let mut s = match connect_with_timeout(&host, port, Duration::from_secs(15)) {
                Ok(s) => s,
                Err(e) => {
                    send_http_error(&mut client, "502 Bad Gateway", &e);
                    return Err(e);
                }
            };
            let mut out = format!("{method} {origin_path} {version}\r\n");
            for h in &raw_headers {
                let lower = h.to_ascii_lowercase();
                if lower.starts_with("proxy-authorization:")
                    || lower.starts_with("proxy-connection:")
                {
                    continue;
                }
                out.push_str(h);
                out.push_str("\r\n");
            }
            out.push_str("\r\n");
            s.write_all(out.as_bytes()).map_err(|e| e.to_string())?;
            s
        }
        RelayTarget::Proxy(upstream) => match upstream.scheme {
            ProxyScheme::Http | ProxyScheme::Https => {
                let mut s = match connect_with_timeout(
                    &upstream.host,
                    upstream.port,
                    Duration::from_secs(15),
                ) {
                    Ok(s) => s,
                    Err(e) => {
                        send_http_error(&mut client, "502 Bad Gateway", &e);
                        return Err(e);
                    }
                };
                let mut out = format!("{method} {target} {version}\r\n");
                for h in &raw_headers {
                    let lower = h.to_ascii_lowercase();
                    if lower.starts_with("proxy-authorization:") {
                        continue;
                    }
                    out.push_str(h);
                    out.push_str("\r\n");
                }
                if let Some(auth) = upstream.basic_auth_header_value() {
                    out.push_str(&format!("Proxy-Authorization: {auth}\r\n"));
                }
                out.push_str("\r\n");
                s.write_all(out.as_bytes()).map_err(|e| e.to_string())?;
                s
            }
            ProxyScheme::Socks5 => {
                let (host, port, origin_path) =
                    extract_http_target_and_origin_path(target, &raw_headers)?;
                let mut s = match connect_via_socks5(upstream, &host, port) {
                    Ok(s) => s,
                    Err(e) => {
                        send_http_error(&mut client, "502 Bad Gateway", &e);
                        return Err(e);
                    }
                };
                let mut out = format!("{method} {origin_path} {version}\r\n");
                for h in &raw_headers {
                    let lower = h.to_ascii_lowercase();
                    if lower.starts_with("proxy-authorization:")
                        || lower.starts_with("proxy-connection:")
                    {
                        continue;
                    }
                    out.push_str(h);
                    out.push_str("\r\n");
                }
                out.push_str("\r\n");
                s.write_all(out.as_bytes()).map_err(|e| e.to_string())?;
                s
            }
        },
    };

    if !leftover.is_empty() {
        let _ = server.write_all(&leftover);
    }
    let _ = client.set_read_timeout(None);
    let _ = client.set_write_timeout(None);
    let _ = server.set_read_timeout(None);
    let _ = server.set_write_timeout(None);
    pipe_bidirectional(client, server);
    Ok(())
}

/* ---------------- Proxy Tester & FlashProxy API Client ---------------- */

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

pub fn test_proxy_connection(proxy_raw: &str) -> Result<ProxyTestResult, String> {
    let parsed = parse_proxy_line(proxy_raw)?;
    let proxy_url = parsed.curl_proxy_url();
    let user_pass = parsed.username.as_deref().map(|u| {
        let p = parsed.password.as_deref().unwrap_or("");
        format!("{u}:{p}")
    });

    let start = Instant::now();
    let mut cmd = Command::new(curl_exe_path());
    apply_no_window(&mut cmd).args([
        "-sS",
        "--max-time",
        "14",
        "--proxy",
        &proxy_url,
    ]);
    if let Some(ref up) = user_pass {
        cmd.args(["--proxy-user", up]);
    }
    cmd.arg("http://ip-api.com/json/?fields=status,country,countryCode,city,isp,query");

    let output = cmd
        .output()
        .map_err(|e| format!("Gagal menjalankan curl.exe untuk tes proxy: {e}"))?;
    let latency_ms = start.elapsed().as_millis() as u64;

    if output.status.success() {
        let body = String::from_utf8_lossy(&output.stdout);
        if let Ok(json) = serde_json::from_str::<Value>(&body) {
            let status = json.get("status").and_then(Value::as_str).unwrap_or("");
            let query_ip = json
                .get("query")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if status == "success" || !query_ip.is_empty() {
                return Ok(ProxyTestResult {
                    ok: true,
                    ip: query_ip,
                    country: json
                        .get("country")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    country_code: json
                        .get("countryCode")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    city: json
                        .get("city")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    isp: json
                        .get("isp")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    latency_ms,
                    masked_proxy: parsed.masked_label(),
                    error: None,
                });
            }
        }
    }

    // Fallback endpoint: api.ipify.org
    let mut fallback = Command::new(curl_exe_path());
    apply_no_window(&mut fallback).args([
        "-sS",
        "--max-time",
        "12",
        "--proxy",
        &proxy_url,
    ]);
    if let Some(ref up) = user_pass {
        fallback.args(["--proxy-user", up]);
    }
    fallback.arg("https://api.ipify.org?format=json");

    if let Ok(fb_out) = fallback.output() {
        let fb_ms = start.elapsed().as_millis() as u64;
        if fb_out.status.success() {
            if let Ok(json) = serde_json::from_slice::<Value>(&fb_out.stdout) {
                if let Some(ip) = json.get("ip").and_then(Value::as_str) {
                    return Ok(ProxyTestResult {
                        ok: true,
                        ip: ip.to_string(),
                        country: String::new(),
                        country_code: String::new(),
                        city: String::new(),
                        isp: String::new(),
                        latency_ms: fb_ms,
                        masked_proxy: parsed.masked_label(),
                        error: None,
                    });
                }
            }
        }
        let err_msg = String::from_utf8_lossy(&fb_out.stderr).trim().to_string();
        if !err_msg.is_empty() {
            return Ok(ProxyTestResult {
                ok: false,
                ip: String::new(),
                country: String::new(),
                country_code: String::new(),
                city: String::new(),
                isp: String::new(),
                latency_ms: fb_ms,
                masked_proxy: parsed.masked_label(),
                error: Some(err_msg),
            });
        }
    }

    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Ok(ProxyTestResult {
        ok: false,
        ip: String::new(),
        country: String::new(),
        country_code: String::new(),
        city: String::new(),
        isp: String::new(),
        latency_ms,
        masked_proxy: parsed.masked_label(),
        error: Some(if stderr.is_empty() {
            "Proxy tidak merespons atau kredensial ditolak".to_string()
        } else {
            stderr
        }),
    })
}

fn sanitize_url_segment(seg: &str) -> Result<String, String> {
    let s = seg.trim();
    if s.is_empty()
        || !s
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err("ID plan FlashProxy tidak valid".to_string());
    }
    Ok(s.to_string())
}

fn flashproxy_request(
    api_key: &str,
    method: &str,
    path: &str,
    json_body: Option<&Value>,
) -> Result<Value, String> {
    let key = api_key.trim();
    if key.is_empty() {
        return Err("API Key FlashProxy wajib diisi".to_string());
    }

    let url = format!("{FLASHPROXY_BASE_URL}{path}");
    let auth_hdr = format!("Authorization: Bearer {key}");

    let mut cmd = Command::new(curl_exe_path());
    apply_no_window(&mut cmd).args([
        "-sS",
        "--max-time",
        "20",
        "-X",
        method,
        "-H",
        &auth_hdr,
        "-H",
        "Accept: application/json",
        "-w",
        "\n__HTTP_CODE__:%{http_code}",
    ]);

    let body_string;
    if let Some(body) = json_body {
        body_string = serde_json::to_string(body)
            .map_err(|e| format!("Gagal serialisasi request FlashProxy: {e}"))?;
        cmd.args(["-H", "Content-Type: application/json", "-d", &body_string]);
    }
    cmd.arg(&url);

    let output = cmd
        .output()
        .map_err(|e| format!("Gagal menghubungi FlashProxy API: {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

    let (raw_body, http_code) = if let Some((body_part, code_part)) = stdout.rsplit_once("\n__HTTP_CODE__:") {
        let code = code_part.trim().parse::<u16>().unwrap_or(0);
        (body_part.trim(), code)
    } else {
        (stdout.trim(), 0)
    };

    if raw_body.is_empty() {
        return Err(if !stderr.is_empty() {
            format!("Gagal koneksi ke FlashProxy API: {stderr}")
        } else {
            format!("Respons kosong dari FlashProxy API (HTTP {http_code})")
        });
    }

    let json: Value = serde_json::from_str(raw_body).map_err(|e| {
        format!("Respons JSON FlashProxy tidak valid (HTTP {http_code}): {e}")
    })?;

    let ok = json.get("success").and_then(Value::as_bool).unwrap_or(http_code < 400);
    if !ok || http_code >= 400 {
        let msg = json
            .pointer("/error/message")
            .and_then(Value::as_str)
            .or_else(|| json.get("error").and_then(Value::as_str))
            .or_else(|| json.get("message").and_then(Value::as_str))
            .unwrap_or("Permintaan FlashProxy API ditolak");
        return Err(format!("FlashProxy API error (HTTP {http_code}): {msg}"));
    }

    Ok(json.get("data").cloned().unwrap_or(json))
}

fn value_as_u64(v: Option<&Value>) -> u64 {
    match v {
        Some(Value::Number(n)) => n.as_u64().or_else(|| n.as_f64().map(|f| f.max(0.0) as u64)).unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse::<u64>().unwrap_or(0),
        _ => 0,
    }
}

fn value_as_f64(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.trim().parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    }
}

pub fn flashproxy_get_overview(api_key: &str) -> Result<FlashProxyOverview, String> {
    let key_data = flashproxy_request(api_key, "GET", "/api/v1/key", None)?;
    let permissions = key_data
        .get("permissions")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let bal_data = flashproxy_request(api_key, "GET", "/api/v1/balance", None).unwrap_or(Value::Null);
    let balance_usd = value_as_f64(
        bal_data
            .get("balance_usd")
            .or_else(|| bal_data.get("balance"))
            .or_else(|| bal_data.get("amount")),
    );
    let currency = bal_data
        .get("currency")
        .and_then(Value::as_str)
        .unwrap_or("USD")
        .to_string();

    let plans_data = flashproxy_request(api_key, "GET", "/api/v1/plans?status=active&limit=50", None)?;
    let arr = plans_data
        .get("plans")
        .and_then(Value::as_array)
        .or_else(|| plans_data.as_array())
        .cloned()
        .unwrap_or_default();

    let plans = arr
        .into_iter()
        .filter_map(|item| {
            let plan_id = item
                .get("plan_id")
                .or_else(|| item.get("id"))
                .and_then(Value::as_str)?
                .trim()
                .to_string();
            if plan_id.is_empty() {
                return None;
            }
            let product = item
                .get("product")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let name = item
                .get("name")
                .or_else(|| item.get("product_name"))
                .and_then(Value::as_str)
                .unwrap_or(&product)
                .to_string();
            Some(FlashProxyPlan {
                plan_id,
                product,
                name,
                status: item
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("active")
                    .to_string(),
                expires_at: item
                    .get("expires_at")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                used_bytes: value_as_u64(item.get("used_bytes")),
                max_bytes: value_as_u64(item.get("max_bytes")),
            })
        })
        .collect();

    Ok(FlashProxyOverview {
        permissions,
        balance_usd,
        currency,
        plans,
    })
}

pub fn flashproxy_get_locations(api_key: &str, plan_id: &str) -> Result<FlashProxyLocations, String> {
    let clean_plan = sanitize_url_segment(plan_id)?;
    let path = format!("/api/v1/plans/{clean_plan}/locations");
    let data = flashproxy_request(api_key, "GET", &path, None)?;

    let product = data
        .get("product")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let any_country = data
        .get("any_country")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let countries = data
        .get("countries")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|c| {
                    let code = c.get("code").and_then(Value::as_str)?.trim().to_string();
                    let name = c
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or(&code)
                        .trim()
                        .to_string();
                    (!code.is_empty()).then_some(FlashProxyCountry { code, name })
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(FlashProxyLocations {
        plan_id: clean_plan,
        product,
        any_country,
        countries,
    })
}

pub fn flashproxy_generate_proxies(
    api_key: &str,
    plan_id: &str,
    count: u32,
    country: &str,
    session: &str,
    sticky_minutes: u32,
    protocol: &str,
    format: &str,
) -> Result<Vec<String>, String> {
    let clean_plan = sanitize_url_segment(plan_id)?;
    let path = format!("/api/v1/plans/{clean_plan}/proxies");
    let clean_count = count.clamp(1, 1000);
    let clean_proto = if protocol.eq_ignore_ascii_case("socks5") {
        "socks5"
    } else {
        "http"
    };
    let clean_session = if session.eq_ignore_ascii_case("sticky") {
        "sticky"
    } else {
        "rotating"
    };
    let clean_format = if format.eq_ignore_ascii_case("url") {
        "url"
    } else {
        "hostport"
    };

    let mut payload = serde_json::json!({
        "count": clean_count,
        "session": clean_session,
        "protocol": clean_proto,
        "format": clean_format
    });

    if let Some(obj) = payload.as_object_mut() {
        let cc = country.trim().to_ascii_uppercase();
        if !cc.is_empty() && cc != "ANY" {
            obj.insert("country".to_string(), Value::String(cc));
        }
        if clean_session == "sticky" {
            obj.insert(
                "sticky_minutes".to_string(),
                Value::from(sticky_minutes.clamp(1, 120)),
            );
        }
    }

    let data = flashproxy_request(api_key, "POST", &path, Some(&payload))?;
    let proxies = data
        .get("proxies")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    if proxies.is_empty() {
        return Err("FlashProxy API tidak mengembalikan baris proxy".to_string());
    }
    Ok(proxies)
}

pub fn flashproxy_get_fixed_ips(
    api_key: &str,
    plan_id: &str,
    protocol: &str,
    limit: u32,
) -> Result<Vec<String>, String> {
    let clean_plan = sanitize_url_segment(plan_id)?;
    let clean_proto = if protocol.eq_ignore_ascii_case("socks5") {
        "socks5"
    } else {
        "http"
    };
    let clean_limit = limit.clamp(1, 1000);
    let path = format!(
        "/api/v1/plans/{clean_plan}/ips?protocol={clean_proto}&format=hostport&limit={clean_limit}"
    );
    let data = flashproxy_request(api_key, "GET", &path, None)?;
    let proxies = data
        .get("proxies")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    if proxies.is_empty() {
        return Err("Tidak ada Fixed IP ditemukan pada plan ini (gunakan Generate Proxy untuk plan rotating)".to_string());
    }
    Ok(proxies)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_all_common_proxy_formats() {
        let p1 = parse_proxy_line("proxy.example.com:8080:demo_user-country-ID:demo_pass").unwrap();
        assert_eq!(p1.scheme, ProxyScheme::Http);
        assert_eq!(p1.host, "proxy.example.com");
        assert_eq!(p1.port, 8080);
        assert_eq!(p1.username.as_deref(), Some("demo_user-country-ID"));
        assert_eq!(p1.password.as_deref(), Some("demo_pass"));

        // Password containing colon
        let p2 = parse_proxy_line("proxy.example.com:6969:demo_user:pa:ss:123").unwrap();
        assert_eq!(p2.password.as_deref(), Some("pa:ss:123"));

        // URL with scheme
        let p3 = parse_proxy_line("socks5://user1:pass1@198.51.100.10:1080").unwrap();
        assert_eq!(p3.scheme, ProxyScheme::Socks5);
        assert_eq!(p3.host, "198.51.100.10");
        assert_eq!(p3.port, 1080);
        assert_eq!(p3.username.as_deref(), Some("user1"));
        assert_eq!(p3.password.as_deref(), Some("pass1"));

        // Scheme + host:port:user:pass
        let p4 = parse_proxy_line("https://gateway.example.net:8443:u2:p2").unwrap();
        assert_eq!(p4.scheme, ProxyScheme::Https);
        assert_eq!(p4.host, "gateway.example.net");
        assert_eq!(p4.port, 8443);
        assert_eq!(p4.username.as_deref(), Some("u2"));
        assert_eq!(p4.password.as_deref(), Some("p2"));

        // user:pass@host:port without scheme
        let p5 = parse_proxy_line("alice:secret@192.0.2.5:3128").unwrap();
        assert_eq!(p5.scheme, ProxyScheme::Http);
        assert_eq!(p5.host, "192.0.2.5");
        assert_eq!(p5.port, 3128);
        assert_eq!(p5.username.as_deref(), Some("alice"));
        assert_eq!(p5.password.as_deref(), Some("secret"));

        // host:port@user:pass
        let p6 = parse_proxy_line("192.0.2.6:3128@bob:pw6").unwrap();
        assert_eq!(p6.host, "192.0.2.6");
        assert_eq!(p6.port, 3128);
        assert_eq!(p6.username.as_deref(), Some("bob"));
        assert_eq!(p6.password.as_deref(), Some("pw6"));

        // Bare host:port & IPv6
        let p7 = parse_proxy_line("127.0.0.1:8888").unwrap();
        assert_eq!(p7.username, None);
        assert_eq!(p7.port, 8888);

        let p8 = parse_proxy_line("[::1]:9050").unwrap();
        assert_eq!(p8.host, "::1");
        assert_eq!(p8.port, 9050);

        assert!(parse_proxy_line("").is_err());
        assert!(parse_proxy_line("# comment").is_err());
        assert!(parse_proxy_line("example.com:0").is_err());
        assert!(parse_proxy_line("example.com:abc").is_err());
    }

    #[test]
    fn test_masked_label_hides_password_and_extracts_country() {
        let p = parse_proxy_line("proxy.example.com:6969:demo_acct-country-ID:super_secret_pw").unwrap();
        let masked = p.masked_label();
        assert_eq!(masked, "proxy.example.com:6969 (ID)");
        assert!(!masked.contains("super_secret_pw"));

        let s = parse_proxy_line("socks5://user:very_secret@198.51.100.2:1080").unwrap();
        let masked_s = s.masked_label();
        assert_eq!(masked_s, "198.51.100.2:1080 [SOCKS5]");
        assert!(!masked_s.contains("very_secret"));
    }

    #[test]
    fn test_parse_proxy_list_summary() {
        let raw = "\n# header comment\n192.0.2.1:8080:u1:p1\nbad_proxy_line\nsocks5://u2:p2@192.0.2.2:1080\n";
        let summary = parse_proxy_list(raw);
        assert_eq!(summary.valid_lines.len(), 2);
        assert_eq!(summary.errors.len(), 1);
        assert_eq!(summary.errors[0].line_number, 4);
    }

    #[test]
    fn test_local_http_connect_relay_injects_basic_auth_and_tunnels() {
        let upstream_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let upstream_port = upstream_listener.local_addr().unwrap().port();
        let expected_auth = STANDARD.encode(b"demo_user:demo_pass");

        let upstream_handle = thread::spawn(move || {
            let (mut conn, _) = upstream_listener.accept().unwrap();
            let (head, _) = read_http_head(&mut conn).unwrap();
            let head_str = String::from_utf8_lossy(&head).to_string();
            assert!(head_str.starts_with("CONNECT target.example.com:443 HTTP/1.1"));
            assert!(head_str.contains(&format!("Proxy-Authorization: Basic {expected_auth}")));
            conn.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .unwrap();
            let mut ping = [0u8; 4];
            conn.read_exact(&mut ping).unwrap();
            assert_eq!(&ping, b"PING");
            conn.write_all(b"PONG").unwrap();
        });

        let parsed = parse_proxy_line(&format!("127.0.0.1:{upstream_port}:demo_user:demo_pass")).unwrap();
        let relay = ProxyRelayManager::new();
        let relay_port = relay.ensure_relay(&parsed).unwrap();

        let mut client = TcpStream::connect(("127.0.0.1", relay_port)).unwrap();
        client
            .write_all(b"CONNECT target.example.com:443 HTTP/1.1\r\nHost: target.example.com:443\r\n\r\n")
            .unwrap();
        let (resp_head, rest) = read_http_head(&mut client).unwrap();
        assert_eq!(parse_http_status_code(&resp_head), Some(200));
        assert!(rest.is_empty());

        client.write_all(b"PING").unwrap();
        let mut pong = [0u8; 4];
        client.read_exact(&mut pong).unwrap();
        assert_eq!(&pong, b"PONG");
        drop(client);
        upstream_handle.join().unwrap();
    }

    #[test]
    fn test_local_socks5_relay_authenticates_and_tunnels() {
        let socks_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let socks_port = socks_listener.local_addr().unwrap().port();

        let socks_handle = thread::spawn(move || {
            let (mut conn, _) = socks_listener.accept().unwrap();
            // Method greeting
            let mut greet = [0u8; 4];
            conn.read_exact(&mut greet).unwrap();
            assert_eq!(greet, [0x05, 0x02, 0x00, 0x02]);
            conn.write_all(&[0x05, 0x02]).unwrap();

            // RFC 1929 user/pass auth
            let mut v = [0u8; 2];
            conn.read_exact(&mut v).unwrap();
            assert_eq!(v[0], 0x01);
            let mut u = vec![0u8; v[1] as usize];
            conn.read_exact(&mut u).unwrap();
            let mut plen = [0u8; 1];
            conn.read_exact(&mut plen).unwrap();
            let mut p = vec![0u8; plen[0] as usize];
            conn.read_exact(&mut p).unwrap();
            assert_eq!(u, b"socks_u");
            assert_eq!(p, b"socks_p");
            conn.write_all(&[0x01, 0x00]).unwrap();

            // CONNECT request (IPv4 93.184.216.34:443)
            let mut req_hdr = [0u8; 4];
            conn.read_exact(&mut req_hdr).unwrap();
            assert_eq!(req_hdr, [0x05, 0x01, 0x00, 0x01]);
            let mut addr_port = [0u8; 6];
            conn.read_exact(&mut addr_port).unwrap();
            conn.write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0x10, 0x00])
                .unwrap();

            let mut msg = [0u8; 5];
            conn.read_exact(&mut msg).unwrap();
            assert_eq!(&msg, b"HELLO");
            conn.write_all(b"WORLD").unwrap();
        });

        let parsed = parse_proxy_line(&format!("socks5://socks_u:socks_p@127.0.0.1:{socks_port}")).unwrap();
        let relay = ProxyRelayManager::new();
        let relay_port = relay.ensure_relay(&parsed).unwrap();

        let mut client = TcpStream::connect(("127.0.0.1", relay_port)).unwrap();
        client
            .write_all(b"CONNECT 93.184.216.34:443 HTTP/1.1\r\nHost: 93.184.216.34:443\r\n\r\n")
            .unwrap();
        let (resp_head, _) = read_http_head(&mut client).unwrap();
        assert_eq!(parse_http_status_code(&resp_head), Some(200));

        client.write_all(b"HELLO").unwrap();
        let mut reply = [0u8; 5];
        client.read_exact(&mut reply).unwrap();
        assert_eq!(&reply, b"WORLD");
        drop(client);
        socks_handle.join().unwrap();
    }

    #[test]
    fn test_profile_relay_hot_swaps_upstream_on_same_port() {
        let up1 = TcpListener::bind("127.0.0.1:0").unwrap();
        let port1 = up1.local_addr().unwrap().port();
        let up2 = TcpListener::bind("127.0.0.1:0").unwrap();
        let port2 = up2.local_addr().unwrap().port();

        let h1 = thread::spawn(move || {
            let (mut conn, _) = up1.accept().unwrap();
            let (head, _) = read_http_head(&mut conn).unwrap();
            assert!(String::from_utf8_lossy(&head).contains("CONNECT one.example:443"));
            conn.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .unwrap();
            let mut b = [0u8; 3];
            conn.read_exact(&mut b).unwrap();
            conn.write_all(b"UP1").unwrap();
        });

        let h2 = thread::spawn(move || {
            let (mut conn, _) = up2.accept().unwrap();
            let (head, _) = read_http_head(&mut conn).unwrap();
            assert!(String::from_utf8_lossy(&head).contains("CONNECT two.example:443"));
            conn.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .unwrap();
            let mut b = [0u8; 3];
            conn.read_exact(&mut b).unwrap();
            conn.write_all(b"UP2").unwrap();
        });

        let relay = ProxyRelayManager::new();
        let p1 = parse_proxy_line(&format!("127.0.0.1:{port1}:u1:p1")).unwrap();
        let p2 = parse_proxy_line(&format!("127.0.0.1:{port2}:u2:p2")).unwrap();

        let relay_port_1 = relay.ensure_profile_relay("standard::Profile 176", &p1).unwrap();
        let mut c1 = TcpStream::connect(("127.0.0.1", relay_port_1)).unwrap();
        c1.write_all(b"CONNECT one.example:443 HTTP/1.1\r\nHost: one.example:443\r\n\r\n")
            .unwrap();
        let (rh1, _) = read_http_head(&mut c1).unwrap();
        assert_eq!(parse_http_status_code(&rh1), Some(200));
        c1.write_all(b"ASK").unwrap();
        let mut r1 = [0u8; 3];
        c1.read_exact(&mut r1).unwrap();
        assert_eq!(&r1, b"UP1");
        drop(c1);

        // Hot-swap upstream for the same profile key -> reuses exact same local port
        relay.update_profile_relay_if_running("standard::Profile 176", &p2);
        let relay_port_2 = relay.ensure_profile_relay("standard::Profile 176", &p2).unwrap();
        assert_eq!(relay_port_1, relay_port_2);

        let mut c2 = TcpStream::connect(("127.0.0.1", relay_port_2)).unwrap();
        c2.write_all(b"CONNECT two.example:443 HTTP/1.1\r\nHost: two.example:443\r\n\r\n")
            .unwrap();
        let (rh2, _) = read_http_head(&mut c2).unwrap();
        assert_eq!(parse_http_status_code(&rh2), Some(200));
        c2.write_all(b"ASK").unwrap();
        let mut r2 = [0u8; 3];
        c2.read_exact(&mut r2).unwrap();
        assert_eq!(&r2, b"UP2");
        drop(c2);

        h1.join().unwrap();
        h2.join().unwrap();
    }

    #[test]
    fn test_profile_relay_direct_passthrough_forwards_http() {
        let origin = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin_port = origin.local_addr().unwrap().port();
        let unused = TcpListener::bind("127.0.0.1:0").unwrap();
        let dead_port = unused.local_addr().unwrap().port();
        drop(unused);

        let origin_handle = thread::spawn(move || {
            let (mut conn, _) = origin.accept().unwrap();
            let (head, _) = read_http_head(&mut conn).unwrap();
            let head_str = String::from_utf8_lossy(&head);
            assert!(head_str.starts_with("GET /ping HTTP/1.1"));
            assert!(!head_str.to_ascii_lowercase().contains("proxy-authorization:"));
            conn.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nPONG")
                .unwrap();
        });

        let relay = ProxyRelayManager::new();
        let dummy = parse_proxy_line(&format!("127.0.0.1:{dead_port}:u:p")).unwrap();
        let relay_port = relay
            .ensure_profile_relay("standard::ProfileDirectTest", &dummy)
            .unwrap();
        relay.set_profile_relay_direct_if_running("standard::ProfileDirectTest");

        let mut client = TcpStream::connect(("127.0.0.1", relay_port)).unwrap();
        let req = format!(
            "GET http://127.0.0.1:{origin_port}/ping HTTP/1.1\r\nHost: 127.0.0.1:{origin_port}\r\nProxy-Connection: keep-alive\r\n\r\n"
        );
        client.write_all(req.as_bytes()).unwrap();
        let (resp_head, mut rest) = read_http_head(&mut client).unwrap();
        assert_eq!(parse_http_status_code(&resp_head), Some(200));
        while rest.len() < 4 {
            let mut buf = [0u8; 16];
            let n = client.read(&mut buf).unwrap();
            if n == 0 {
                break;
            }
            rest.extend_from_slice(&buf[..n]);
        }
        assert_eq!(&rest[..4], b"PONG");
        origin_handle.join().unwrap();
    }
}
