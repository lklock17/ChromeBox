//! Auto-solver reCAPTCHA (audio challenge) untuk auto-login ChromeBox.
//!
//! Diadaptasi dari `browser_login.py` (CaptchaSolver + Deepgram Nova-2 speech-to-text).
//! Karena auto-login ChromeBox menggerakkan Chrome asli via Windows UI Automation
//! (tanpa Playwright), solver ini terhubung ke Chrome lewat CDP (Chrome DevTools
//! Protocol) memakai WebSocket minimal berbasis `std::net::TcpStream`.
//!
//! Catatan penting: iframe reCAPTCHA (anchor/bframe) adalah OOPIF sehingga TIDAK
//! muncul di `Page.getFrameTree`; target-nya diambil dari endpoint HTTP `/json/list`
//! (type `iframe`) dan masing-masing punya WebSocket CDP sendiri.

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const DEEPGRAM_URL: &str = "https://api.deepgram.com/v1/listen?model=nova-2&smart_format=true";
const PREFERRED_CDP_PORT: u16 = 9222;

/// Key cadangan bawaan (failover) — sama seperti di browser_login.py.
const BACKUP_DEEPGRAM_KEYS: [&str; 2] = [
    "d5780eb594fcac21ed25bedf0508b1f6ac6fee6f",
    "dc4adebd4d30639c3f16bdf8542d7bf6a3f03911",
];

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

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

fn apply_no_window(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Urutan key Deepgram: key dari Pengaturan ChromeBox -> `D:\survey\settings.json` -> key cadangan.
pub fn deepgram_keys(store_key: &str) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    let mut push = |k: &str| {
        let t = k.trim().to_string();
        if !t.is_empty() && !keys.contains(&t) {
            keys.push(t);
        }
    };
    push(store_key);
    if let Ok(raw) = std::fs::read_to_string(r"D:\survey\settings.json") {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            if let Some(k) = val.get("deepgramApiKey").and_then(Value::as_str) {
                push(k);
            }
        }
    }
    for bk in BACKUP_DEEPGRAM_KEYS {
        push(bk);
    }
    keys
}

/// Ambil port lokal kosong untuk `--remote-debugging-port` per job auto-login.
pub fn pick_free_port() -> u16 {
    TcpListener::bind(("127.0.0.1", 0))
        .ok()
        .and_then(|l| l.local_addr().ok())
        .map(|a| a.port())
        .unwrap_or(0)
}

/// Port CDP yang dipakai saat launch Chrome: utamakan 9222 (agar bisa dipakai ulang
/// oleh proses Chrome berikutnya), fallback ke port acak bila 9222 sedang terpakai.
pub fn choose_cdp_port() -> u16 {
    if TcpListener::bind(("127.0.0.1", PREFERRED_CDP_PORT)).is_ok() {
        return PREFERRED_CDP_PORT;
    }
    pick_free_port()
}

pub fn clean_transcript(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == ' ')
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn parse_deepgram_transcript(raw: &str) -> Option<String> {
    let val: Value = serde_json::from_str(raw.trim()).ok()?;
    let txt = val
        .get("results")?
        .get("channels")?
        .as_array()?
        .first()?
        .get("alternatives")?
        .as_array()?
        .first()?
        .get("transcript")?
        .as_str()?
        .trim()
        .to_string();
    if txt.is_empty() {
        None
    } else {
        Some(txt)
    }
}

fn temp_audio_path() -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "chromebox_rc_{}_{}.mp3",
        std::process::id(),
        nanos
    ))
}

fn download_audio(url: &str, out: &Path, timeout_secs: u32) -> Result<u64, String> {
    let mut cmd = Command::new(curl_exe_path());
    apply_no_window(&mut cmd);
    cmd.arg("-sS")
        .arg("-L")
        .arg("--max-time")
        .arg(timeout_secs.to_string())
        .arg("-A")
        .arg("Mozilla/5.0")
        .arg("-o")
        .arg(out)
        .arg("-w")
        .arg("%{http_code}")
        .arg(url);
    let output = cmd
        .output()
        .map_err(|_| "Gagal menjalankan curl untuk unduh audio".to_string())?;
    if !output.status.success() {
        return Err("curl gagal mengunduh audio".to_string());
    }
    let code = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u16>()
        .unwrap_or(0);
    if code != 200 {
        return Err(format!("HTTP {code} saat mengunduh audio"));
    }
    Ok(std::fs::metadata(out).map(|m| m.len()).unwrap_or(0))
}

fn deepgram_request(audio_path: &Path, key: &str) -> Result<String, String> {
    let mut cmd = Command::new(curl_exe_path());
    apply_no_window(&mut cmd);
    let data_arg = format!("--data-binary@{}", audio_path.to_string_lossy());
    cmd.arg("-sS")
        .arg("--max-time")
        .arg("30")
        .arg("-X")
        .arg("POST")
        .arg("-H")
        .arg(format!("Authorization: Token {key}"))
        .arg("-H")
        .arg("Content-Type: audio/mp3")
        .arg("-A")
        .arg("Mozilla/5.0")
        .arg(&data_arg)
        .arg("-w")
        .arg("\n__CB_HTTP__:%{http_code}")
        .arg(DEEPGRAM_URL);
    let output = cmd
        .output()
        .map_err(|_| "Gagal menjalankan curl untuk Deepgram".to_string())?;
    if !output.status.success() {
        return Err("curl gagal menghubungi Deepgram".to_string());
    }
    let raw = String::from_utf8_lossy(&output.stdout).to_string();
    let marker = "\n__CB_HTTP__:";
    let (code, body) = if let Some(idx) = raw.rfind(marker) {
        let code = raw[idx + marker.len()..].trim().parse::<u16>().unwrap_or(0);
        (code, raw[..idx].to_string())
    } else {
        (0, raw)
    };
    if code != 200 {
        let snippet: String = body.chars().take(160).collect();
        return Err(format!("HTTP {code}: {snippet}"));
    }
    parse_deepgram_transcript(&body)
        .ok_or_else(|| "Respons Deepgram tidak berisi transkrip".to_string())
}

fn transcribe_audio(
    audio_path: &Path,
    keys: &[String],
    log: &mut dyn FnMut(&str),
) -> Result<String, String> {
    let mut last_err = String::new();
    for (idx, key) in keys.iter().enumerate() {
        let k = key.trim();
        if k.is_empty() {
            continue;
        }
        match deepgram_request(audio_path, k) {
            Ok(txt) if !txt.trim().is_empty() => return Ok(txt),
            Ok(_) => last_err = "Deepgram tidak mengembalikan hasil transkripsi".to_string(),
            Err(e) => {
                last_err = e.clone();
                let short_key: String = k.chars().take(8).collect();
                log(&format!(
                    "[!] [Captcha] Deepgram key #{} ({short_key}...) gagal: {e} -> mencoba key cadangan...",
                    idx + 1
                ));
            }
        }
    }
    Err(if last_err.is_empty() {
        "Semua Deepgram API key gagal".to_string()
    } else {
        last_err
    })
}


// ---------------------------------------------------------------------------
// Minimal WebSocket + CDP (Chrome DevTools Protocol) client
// ---------------------------------------------------------------------------

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4)
}

fn http_get_local(port: u16, path: &str) -> Result<String, String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .map_err(|e| format!("gagal konek CDP 127.0.0.1:{port}: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(1200)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(1200)));
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("gagal kirim request CDP: {e}"))?;

    let mut chunk = [0u8; 4096];
    let mut data: Vec<u8> = Vec::new();
    let header_end = loop {
        if let Some(he) = find_header_end(&data) {
            break Some(he);
        }
        if data.len() > 256 * 1024 {
            break None;
        }
        match stream.read(&mut chunk) {
            Ok(0) => break find_header_end(&data),
            Ok(n) => data.extend_from_slice(&chunk[..n]),
            Err(_) => break find_header_end(&data),
        }
    };
    let Some(he) = header_end else {
        return Err("respons HTTP CDP tidak valid".to_string());
    };
    let head = String::from_utf8_lossy(&data[..he]).to_string();
    if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
        return Err(format!(
            "CDP HTTP {}",
            head.lines().next().unwrap_or("").trim()
        ));
    }
    let content_len = head.lines().find_map(|line| {
        let (k, v) = line.split_once(':')?;
        if k.trim().eq_ignore_ascii_case("content-length") {
            v.trim().parse::<usize>().ok()
        } else {
            None
        }
    });
    if let Some(cl) = content_len {
        // Baca sampai body lengkap saja (tidak menunggu koneksi keep-alive ditutup).
        while data.len() < he + cl {
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => data.extend_from_slice(&chunk[..n]),
                Err(_) => break,
            }
        }
        let end = (he + cl).min(data.len());
        return Ok(String::from_utf8_lossy(&data[he..end]).to_string());
    }
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => data.extend_from_slice(&chunk[..n]),
            Err(_) => break,
        }
    }
    Ok(String::from_utf8_lossy(&data[he..]).to_string())
}

fn ws_encode_frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 14);
    out.push(0x80 | (opcode & 0x0F));
    let len = payload.len();
    if len < 126 {
        out.push(0x80 | (len as u8));
    } else if len <= 0xFFFF {
        out.push(0x80 | 126);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        out.push(0x80 | 127);
        out.extend_from_slice(&(len as u64).to_be_bytes());
    }
    let mask = [0x37u8, 0xFA, 0x21, 0x3D];
    out.extend_from_slice(&mask);
    for (i, byte) in payload.iter().enumerate() {
        out.push(byte ^ mask[i % 4]);
    }
    out
}

fn ws_send_frame(stream: &mut TcpStream, opcode: u8, payload: &[u8]) -> Result<(), String> {
    let frame = ws_encode_frame(opcode, payload);
    stream
        .write_all(&frame)
        .map_err(|e| format!("gagal kirim frame WS: {e}"))
}

fn ws_read_frame(stream: &mut TcpStream) -> Result<(u8, bool, Vec<u8>), String> {
    let mut h = [0u8; 2];
    stream
        .read_exact(&mut h)
        .map_err(|e| format!("koneksi CDP terputus: {e}"))?;
    let fin = h[0] & 0x80 != 0;
    let opcode = h[0] & 0x0F;
    let masked = h[1] & 0x80 != 0;
    let mut len = (h[1] & 0x7F) as u64;
    if len == 126 {
        let mut b = [0u8; 2];
        stream.read_exact(&mut b).map_err(|e| e.to_string())?;
        len = u16::from_be_bytes(b) as u64;
    } else if len == 127 {
        let mut b = [0u8; 8];
        stream.read_exact(&mut b).map_err(|e| e.to_string())?;
        len = u64::from_be_bytes(b);
    }
    if len > 8 * 1024 * 1024 {
        return Err("frame WS terlalu besar".to_string());
    }
    let mask = if masked {
        let mut m = [0u8; 4];
        stream.read_exact(&mut m).map_err(|e| e.to_string())?;
        Some(m)
    } else {
        None
    };
    let mut data = vec![0u8; len as usize];
    if len > 0 {
        stream.read_exact(&mut data).map_err(|e| e.to_string())?;
    }
    if let Some(m) = mask {
        for (i, b) in data.iter_mut().enumerate() {
            *b ^= m[i % 4];
        }
    }
    Ok((opcode, fin, data))
}


fn ws_recv_text(stream: &mut TcpStream) -> Result<String, String> {
    let mut assembled: Vec<u8> = Vec::new();
    loop {
        let (opcode, fin, data) = ws_read_frame(stream)?;
        match opcode {
            0x1 | 0x2 | 0x0 => {
                assembled.extend_from_slice(&data);
                if fin {
                    break;
                }
            }
            0x9 => {
                let _ = ws_send_frame(stream, 0xA, &data);
            }
            0xA => {}
            0x8 => return Err("koneksi CDP ditutup Chrome".to_string()),
            _ => {}
        }
    }
    String::from_utf8(assembled).map_err(|e| e.to_string())
}

fn ws_connect(hostport: &str, path: &str) -> Result<TcpStream, String> {
    let mut stream =
        TcpStream::connect(hostport).map_err(|e| format!("gagal konek WS CDP: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));

    let mut key_bytes = [0u8; 16];
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let seed = nanos ^ ((std::process::id() as u64) << 32);
    for (i, b) in key_bytes.iter_mut().enumerate() {
        *b = ((seed >> ((i % 8) * 8)) as u8) ^ (i as u8).wrapping_mul(37);
    }
    let key = STANDARD.encode(key_bytes);
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {hostport}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("gagal kirim handshake WS: {e}"))?;

    let mut head: Vec<u8> = Vec::new();
    let mut b = [0u8; 1];
    loop {
        let n = stream
            .read(&mut b)
            .map_err(|e| format!("gagal baca handshake WS: {e}"))?;
        if n == 0 {
            return Err("koneksi WS ditutup saat handshake".to_string());
        }
        head.push(b[0]);
        if head.len() >= 4 && &head[head.len() - 4..] == b"\r\n\r\n" {
            break;
        }
        if head.len() > 8192 {
            return Err("header WS terlalu panjang".to_string());
        }
    }
    let head_text = String::from_utf8_lossy(&head);
    if !head_text.starts_with("HTTP/1.1 101") {
        return Err(format!(
            "WS handshake gagal: {}",
            head_text.lines().next().unwrap_or("")
        ));
    }
    Ok(stream)
}


pub struct CdpClient {
    stream: TcpStream,
    next_id: u64,
}

impl CdpClient {
    pub fn connect_ws_url(ws_url: &str) -> Result<Self, String> {
        let rest = ws_url
            .trim()
            .strip_prefix("ws://")
            .ok_or_else(|| "URL WebSocket CDP tidak didukung".to_string())?;
        let (hostport, path) = match rest.split_once('/') {
            Some((h, p)) => (h, format!("/{p}")),
            None => (rest, "/".to_string()),
        };
        let stream = ws_connect(hostport, &path)?;
        Ok(Self {
            stream,
            next_id: 1,
        })
    }

    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let msg = json!({ "id": id, "method": method, "params": params }).to_string();
        let frame = ws_encode_frame(0x1, msg.as_bytes());
        self.stream
            .write_all(&frame)
            .map_err(|e| format!("gagal kirim perintah CDP ({method}): {e}"))?;
        for _ in 0..400 {
            let text = ws_recv_text(&mut self.stream)?;
            let Ok(val) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            if val.get("id").and_then(Value::as_i64) == Some(id as i64) {
                if let Some(err) = val.get("error") {
                    let msg = err
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("CDP error");
                    return Err(msg.to_string());
                }
                return Ok(val.get("result").cloned().unwrap_or(Value::Null));
            }
        }
        Err(format!("tidak ada respons CDP untuk {method}"))
    }

    /// Evaluasi JS di default execution context target ini (page utama atau iframe target).
    pub fn eval(&mut self, expr: &str) -> Result<Value, String> {
        let res = self.call(
            "Runtime.evaluate",
            json!({
                "expression": expr,
                "returnByValue": true,
                "awaitPromise": true,
                "userGesture": true
            }),
        )?;
        if let Some(ex) = res.get("exceptionDetails") {
            let msg = ex
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("JS error");
            return Err(msg.to_string());
        }
        Ok(res
            .get("result")
            .and_then(|r| r.get("value"))
            .cloned()
            .unwrap_or(Value::Null))
    }
}

#[derive(Debug, Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

fn value_to_rect(val: &Value) -> Option<Rect> {
    let obj = val.as_object()?;
    Some(Rect {
        x: obj.get("x")?.as_f64()?,
        y: obj.get("y")?.as_f64()?,
        w: obj.get("w")?.as_f64()?,
        h: obj.get("h")?.as_f64()?,
    })
}

fn eval_value(cdp: &mut CdpClient, js: &str) -> Value {
    cdp.eval(js).unwrap_or(Value::Null)
}

fn eval_bool(cdp: &mut CdpClient, js: &str) -> bool {
    eval_value(cdp, js).as_bool().unwrap_or(false)
}

fn eval_rect(cdp: &mut CdpClient, js: &str) -> Option<Rect> {
    value_to_rect(&cdp.eval(js).ok()?)
}

fn mouse_click(cdp: &mut CdpClient, x: f64, y: f64) {
    let _ = cdp.call(
        "Input.dispatchMouseEvent",
        json!({ "type": "mousePressed", "x": x, "y": y, "button": "left", "clickCount": 1 }),
    );
    std::thread::sleep(Duration::from_millis(60));
    let _ = cdp.call(
        "Input.dispatchMouseEvent",
        json!({ "type": "mouseReleased", "x": x, "y": y, "button": "left", "clickCount": 1 }),
    );
}


// ---------------------------------------------------------------------------
// Target discovery (page + iframe OOPIF reCAPTCHA) via HTTP /json/list
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct RcTargets {
    pub page_ws: Option<String>,
    pub anchor_ws: Option<String>,
    pub bframe_ws: Option<String>,
}

/// Parse daftar target CDP (`/json/list`).
/// - `page`: tab login (diutamakan yang URL-nya memuat `prefer_job_id`, mis. "login-6")
/// - `anchor` / `bframe`: iframe reCAPTCHA (OOPIF, punya WebSocket sendiri)
pub fn parse_targets(list_json: &str, prefer_job_id: &str) -> RcTargets {
    let mut out = RcTargets::default();
    let Ok(val) = serde_json::from_str::<Value>(list_json.trim()) else {
        return out;
    };
    let Some(arr) = val.as_array() else {
        return out;
    };
    let prefer_lc = prefer_job_id.trim().to_lowercase();
    let mut best_page: Option<(i32, String)> = None;

    for item in arr {
        let ttype = item.get("type").and_then(Value::as_str).unwrap_or("");
        let url = item.get("url").and_then(Value::as_str).unwrap_or("");
        let ws = item
            .get("webSocketDebuggerUrl")
            .and_then(Value::as_str)
            .unwrap_or("");
        if ws.is_empty() {
            continue;
        }
        let lc = url.to_lowercase();

        if ttype == "iframe" {
            if lc.contains("recaptcha") && lc.contains("anchor") && out.anchor_ws.is_none() {
                out.anchor_ws = Some(ws.to_string());
            } else if lc.contains("bframe") && out.bframe_ws.is_none() {
                out.bframe_ws = Some(ws.to_string());
            }
            continue;
        }
        if ttype != "page" {
            continue;
        }
        if !(lc.starts_with("http://") || lc.starts_with("https://")) {
            continue;
        }
        let mut score: i32 = 1;
        if lc.contains("google.com") {
            score = 30;
        }
        if lc.contains("accounts.google.com") {
            score = 50;
        }
        if !prefer_lc.is_empty() && lc.contains(&prefer_lc) {
            score += 100;
        }
        if best_page.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
            best_page = Some((score, ws.to_string()));
        }
    }

    out.page_ws = best_page.map(|(_, ws)| ws);
    out
}

fn fetch_targets(port: u16, prefer: &str) -> Result<RcTargets, String> {
    let raw = http_get_local(port, "/json/list")?;
    let parsed = parse_targets(&raw, prefer);
    if parsed.page_ws.is_none() && parsed.anchor_ws.is_none() && parsed.bframe_ws.is_none() {
        return Err("CDP tidak mengembalikan target halaman".to_string());
    }
    Ok(parsed)
}

/// Pastikan port benar-benar server CDP Chrome (bukan layanan lain yang kebetulan memakai port).
fn port_has_cdp(port: u16) -> bool {
    match http_get_local(port, "/json/version") {
        Ok(body) => serde_json::from_str::<Value>(body.trim())
            .map(|v| v.get("Browser").and_then(Value::as_str).is_some())
            .unwrap_or(false),
        Err(_) => false,
    }
}

/// Port dari file `DevToolsActivePort` (ditulis Chrome bila remote debugging aktif).
fn devtools_file_ports() -> Vec<u16> {
    let mut out: Vec<u16> = Vec::new();
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        dirs.push(Path::new(&local).join("Google").join("Chrome").join("User Data"));
        dirs.push(Path::new(&local).join("Chromium").join("User Data"));
    }
    for dir in dirs {
        if let Ok(raw) = std::fs::read_to_string(dir.join("DevToolsActivePort")) {
            if let Some(first) = raw.lines().next() {
                if let Ok(p) = first.trim().parse::<u16>() {
                    if p > 0 && !out.contains(&p) {
                        out.push(p);
                    }
                }
            }
        }
    }
    out
}

fn cdp_candidate_ports(job_port: u16) -> Vec<u16> {
    let mut out: Vec<u16> = Vec::new();
    let mut push = |p: u16| {
        if p != 0 && !out.contains(&p) {
            out.push(p);
        }
    };
    push(job_port);
    push(PREFERRED_CDP_PORT);
    for p in devtools_file_ports() {
        push(p);
    }
    out
}

fn connect_cdp(job_port: u16, prefer: &str) -> Result<(u16, RcTargets), String> {
    let candidates = cdp_candidate_ports(job_port);
    let mut last_err = String::from("CDP Chrome tidak bisa dihubungi");
    for _ in 0..4 {
        for &port in &candidates {
            if !port_has_cdp(port) {
                continue;
            }
            match fetch_targets(port, prefer) {
                Ok(t) if t.page_ws.is_some() => return Ok((port, t)),
                Ok(t) if t.anchor_ws.is_some() || t.bframe_ws.is_some() => return Ok((port, t)),
                Ok(_) => last_err = "Tab login tidak ditemukan di CDP".to_string(),
                Err(e) => last_err = e,
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err(last_err)
}


// ---------------------------------------------------------------------------
// JavaScript snippets (mirror dari browser_login.py CaptchaSolver)
// ---------------------------------------------------------------------------

const JS_PASSWORD_VISIBLE: &str = r#"(() => {
  const el = document.querySelector('input[type="password"]');
  if (!el) return false;
  const r = el.getBoundingClientRect();
  return r.width > 0 && r.height > 0;
})()"#;

const JS_ANCHOR_STATE: &str = r#"(() => {
  const cb = document.querySelector('#recaptcha-anchor, .recaptcha-checkbox, div[role="checkbox"]');
  if (!cb) return { found: false, checked: false };
  const anchor = document.querySelector('#recaptcha-anchor') || cb;
  const checked = anchor.getAttribute('aria-checked') === 'true';
  const r = cb.getBoundingClientRect();
  return { found: r.width > 0 && r.height > 0, checked: checked, x: r.left, y: r.top, w: r.width, h: r.height };
})()"#;

const JS_CLICK_CHECKBOX: &str = r#"(() => {
  const el = document.querySelector('#recaptcha-anchor') ||
             document.querySelector('.recaptcha-checkbox, div[role="checkbox"], span#recaptcha-anchor');
  if (!el) return false;
  try { el.scrollIntoView({ behavior: 'instant', block: 'center' }); } catch (e) {}
  el.click();
  try { el.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, view: window })); } catch (e) {}
  return true;
})()"#;

const JS_ANCHOR_IFRAME_RECT: &str = r#"(() => {
  for (const f of Array.from(document.querySelectorAll('iframe'))) {
    const src = (f.getAttribute('src') || '').toLowerCase();
    const title = (f.getAttribute('title') || '').toLowerCase();
    const isAnchor = (src.indexOf('recaptcha') >= 0 && src.indexOf('anchor') >= 0) ||
                     (title.indexOf('recaptcha') >= 0 && title.indexOf('challenge') < 0);
    if (!isAnchor) continue;
    const r = f.getBoundingClientRect();
    if (r.width < 40 || r.height < 30) continue;
    return { x: r.left, y: r.top, w: r.width, h: r.height };
  }
  return null;
})()"#;

const JS_BFRAME_IFRAME_RECT: &str = r#"(() => {
  for (const f of Array.from(document.querySelectorAll('iframe'))) {
    const src = (f.getAttribute('src') || '').toLowerCase();
    const title = (f.getAttribute('title') || '').toLowerCase();
    const isB = src.indexOf('bframe') >= 0 || title.indexOf('challenge') >= 0;
    if (!isB) continue;
    const r = f.getBoundingClientRect();
    if (r.width < 100 || r.height < 80) continue;
    return { x: r.left, y: r.top, w: r.width, h: r.height };
  }
  return null;
})()"#;

/// Element challenge (image select / audio) sedang tampil di dalam bframe.
const JS_CHALLENGE_VISIBLE: &str = r#"(() => {
  const sels = ['#rc-imageselect', '#recaptcha-audio-button', '#audio-response', '#recaptcha-verify-button'];
  for (const s of sels) {
    const el = document.querySelector(s);
    if (!el) continue;
    const r = el.getBoundingClientRect();
    if (r.width > 0 && r.height > 0) return true;
  }
  return false;
})()"#;

const JS_AUDIO_INPUT_VISIBLE: &str = r#"(() => {
  const el = document.querySelector('#audio-response');
  if (!el) return false;
  const r = el.getBoundingClientRect();
  return r.width > 0 && r.height > 0;
})()"#;

const JS_CLICK_AUDIO_BTN: &str = r#"(() => {
  const el = document.querySelector('#recaptcha-audio-button') ||
             document.querySelector('.rc-button-audio, button[title*="audio" i], [aria-label*="audio" i]');
  if (!el) return false;
  try { el.scrollIntoView({ behavior: 'instant', block: 'center' }); } catch (e) {}
  el.click();
  try { el.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, view: window })); } catch (e) {}
  return true;
})()"#;

const JS_AUDIO_URL: &str = r#"(() => {
  const link = document.querySelector('.rc-audiochallenge-tdownload-link, a[href*="payload"]');
  if (link && link.href) return link.href;
  const audio = document.querySelector('#audio-source, audio[src*="payload"]');
  if (audio) return audio.src || audio.getAttribute('src') || '';
  return '';
})()"#;

const JS_CLICK_NEXT: &str = r#"(() => {
  const direct = document.querySelector('#identifierNext, #passwordNext');
  if (direct) {
    const r = direct.getBoundingClientRect();
    if (r.width > 0 && r.height > 0) { direct.click(); return true; }
  }
  const wanted = ['next', 'selanjutnya', 'berikutnya'];
  const btns = Array.from(document.querySelectorAll('button, div[role="button"]'));
  for (const b of btns) {
    const t = (b.innerText || b.textContent || '').trim().toLowerCase();
    if (wanted.indexOf(t) < 0) continue;
    const r = b.getBoundingClientRect();
    if (r.width < 5 || r.height < 5) continue;
    b.click();
    return true;
  }
  return false;
})()"#;

fn js_elem_rect(selector: &str) -> String {
    format!(
        r#"(() => {{
  const el = document.querySelector('{selector}');
  if (!el) return null;
  const r = el.getBoundingClientRect();
  if (r.width < 4 || r.height < 4) return null;
  return {{ x: r.left, y: r.top, w: r.width, h: r.height }};
}})()"#
    )
}

fn js_fill_and_verify(code: &str) -> String {
    let code_json = serde_json::to_string(code).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r#"(() => {{
  const inp = document.querySelector('#audio-response');
  if (!inp) return false;
  try {{ inp.focus(); }} catch (e) {{}}
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
  setter.call(inp, {code_json});
  inp.dispatchEvent(new Event('input', {{ bubbles: true }}));
  inp.dispatchEvent(new Event('change', {{ bubbles: true }}));
  const btn = document.querySelector('#recaptcha-verify-button');
  if (btn) {{ btn.click(); }}
  return true;
}})()"#
    )
}


// ---------------------------------------------------------------------------
// Solver (mirror browser_login.py: CaptchaSolver.solve)
// ---------------------------------------------------------------------------

struct RcSolver {
    port: u16,
    prefer: String,
    page: CdpClient,
}

impl RcSolver {
    fn targets(&self) -> RcTargets {
        fetch_targets(self.port, &self.prefer).unwrap_or_default()
    }

    fn password_visible(&mut self) -> bool {
        eval_bool(&mut self.page, JS_PASSWORD_VISIBLE)
    }

    fn click_page(&mut self, x: f64, y: f64) {
        mouse_click(&mut self.page, x, y);
    }

    fn page_rect(&mut self, js: &str) -> Option<Rect> {
        eval_rect(&mut self.page, js)
    }

    /// Evaluasi JS di dalam frame anchor (target iframe sendiri).
    fn anchor_eval(&mut self, js: &str) -> Option<Value> {
        let ws = self.targets().anchor_ws?;
        let mut client = CdpClient::connect_ws_url(&ws).ok()?;
        client.eval(js).ok()
    }

    /// Evaluasi JS di dalam frame bframe (target iframe sendiri).
    fn bframe_eval(&mut self, js: &str) -> Option<Value> {
        let ws = self.targets().bframe_ws?;
        let mut client = CdpClient::connect_ws_url(&ws).ok()?;
        client.eval(js).ok()
    }

    fn bframe_rect(&mut self, js: &str) -> Option<Rect> {
        value_to_rect(&self.bframe_eval(js)?)
    }

    /// Challenge (gambar/audio) sedang terbuka di bframe?
    fn challenge_open(&mut self) -> bool {
        if self.page_rect(JS_BFRAME_IFRAME_RECT).is_some() {
            return true;
        }
        self.bframe_eval(JS_CHALLENGE_VISIBLE)
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }
}

/// Klik checkbox reCAPTCHA. Return `true` bila checkbox sudah tercentang sebelumnya
/// (dan tombol Next sudah diklik).
fn click_anchor_checkbox(s: &mut RcSolver, log: &mut dyn FnMut(&str)) -> bool {
    let state = s.anchor_eval(JS_ANCHOR_STATE).unwrap_or(Value::Null);
    if state
        .get("checked")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        log("[+] [Captcha] reCAPTCHA sudah tercentang.");
        let _ = eval_bool(&mut s.page, JS_CLICK_NEXT);
        std::thread::sleep(Duration::from_millis(1200));
        return true;
    }
    let cb_rect = value_to_rect(&state);
    if let Some(iframe) = s.page_rect(JS_ANCHOR_IFRAME_RECT) {
        let (rel_x, rel_y) = match cb_rect {
            Some(b) => (b.x + b.w / 2.0, b.y + b.h / 2.0),
            None => (28.0, iframe.h / 2.0),
        };
        let x = iframe.x + rel_x;
        let y = iframe.y + rel_y;
        s.click_page(x, y);
        log(&format!(
            "[*] [Captcha] Mengklik checkbox reCAPTCHA via mouse ({x:.0},{y:.0})..."
        ));
        return false;
    }
    if let Some(v) = s.anchor_eval(JS_CLICK_CHECKBOX) {
        if v.as_bool().unwrap_or(false) {
            log("[*] [Captcha] Mengklik checkbox reCAPTCHA via JS...");
            return false;
        }
    }
    log("[!] [Captcha] Checkbox reCAPTCHA tidak bisa diklik");
    false
}


/// Selesaikan audio challenge di bframe (klik tombol audio, unduh audio,
/// transkripsi Deepgram, isi jawaban, klik verify).
fn solve_audio_challenge(
    s: &mut RcSolver,
    keys: &[String],
    log: &mut dyn FnMut(&str),
) -> bool {
    for inner in 0..5 {
        if s.password_visible() {
            log("[+] [Captcha] Halaman password terbuka. Captcha selesai.");
            return true;
        }
        if !s.challenge_open() {
            log("[+] [Captcha] Frame tantangan tertutup — reCAPTCHA selesai!");
            let _ = eval_bool(&mut s.page, JS_CLICK_NEXT);
            std::thread::sleep(Duration::from_millis(1500));
            return true;
        }

        let audio_input_visible = s
            .bframe_eval(JS_AUDIO_INPUT_VISIBLE)
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !audio_input_visible {
            let mut clicked = false;
            let iframe_rect = s.page_rect(JS_BFRAME_IFRAME_RECT);
            let btn_rect = s.bframe_rect(&js_elem_rect(
                "#recaptcha-audio-button, .rc-button-audio, button[title*=\"audio\" i], [aria-label*=\"audio\" i]",
            ));
            if let (Some(ir), Some(br)) = (iframe_rect, btn_rect) {
                s.click_page(ir.x + br.x + br.w / 2.0, ir.y + br.y + br.h / 2.0);
                clicked = true;
                log("[*] [Captcha] Mengklik tombol audio challenge via mouse...");
            }
            if !clicked {
                if let Some(v) = s.bframe_eval(JS_CLICK_AUDIO_BTN) {
                    if v.as_bool().unwrap_or(false) {
                        clicked = true;
                        log("[*] [Captcha] Mengklik tombol audio challenge via JS...");
                    }
                }
            }
            if clicked {
                std::thread::sleep(Duration::from_millis(2500));
            } else {
                log("[!] [Captcha] Tombol audio tidak terlihat di frame tantangan...");
                std::thread::sleep(Duration::from_millis(1500));
            }
        }

        let body = s
            .bframe_eval("(() => document.body ? document.body.innerText.toLowerCase() : '')()")
            .and_then(|v| v.as_str().map(|x| x.to_string()))
            .unwrap_or_default();
        if [
            "try again later",
            "coba lagi nanti",
            "automated queries",
            "kueri otomatis",
            "cannot process",
            "tidak dapat memproses",
        ]
        .iter()
        .any(|k| body.contains(k))
        {
            log("[!] [Captcha] Blokir audio / permintaan otomatis terdeteksi (Try again later).");
            return false;
        }

        let audio_url = s
            .bframe_eval(JS_AUDIO_URL)
            .and_then(|v| v.as_str().map(|x| x.to_string()))
            .unwrap_or_default();
        if audio_url.is_empty() {
            log("[!] [Captcha] URL audio tidak ditemukan. Mengulang...");
            std::thread::sleep(Duration::from_millis(1500));
            continue;
        }
        log("[*] [Captcha] Mengunduh audio tantangan reCAPTCHA...");
        let tmp_path = temp_audio_path();
        match download_audio(&audio_url, &tmp_path, 30) {
            Ok(size) if size > 0 => log(&format!("[*] [Captcha] Audio terunduh ({size} bytes).")),
            Ok(_) => {
                log("[!] [Captcha] Audio kosong setelah diunduh");
                let _ = std::fs::remove_file(&tmp_path);
                std::thread::sleep(Duration::from_millis(1200));
                continue;
            }
            Err(e) => {
                log(&format!("[!] [Captcha] Gagal unduh audio: {e}"));
                let _ = std::fs::remove_file(&tmp_path);
                std::thread::sleep(Duration::from_millis(1200));
                continue;
            }
        }

        log("[*] [Captcha] Mengirim audio ke Deepgram Nova-2...");
        let transcript_res = transcribe_audio(&tmp_path, keys, &mut *log);
        let _ = std::fs::remove_file(&tmp_path);
        let transcript = match transcript_res {
            Ok(t) => t,
            Err(e) => {
                log(&format!("[!] [Captcha] Deepgram gagal: {e}"));
                std::thread::sleep(Duration::from_millis(800));
                continue;
            }
        };
        let code = clean_transcript(&transcript);
        log(&format!("[+] [Captcha] Hasil transkripsi: '{code}'"));
        if code.is_empty() {
            continue;
        }

        let fill_js = js_fill_and_verify(&code);
        let filled = s
            .bframe_eval(&fill_js)
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !filled {
            log("[!] [Captcha] Kolom jawaban audio tidak ditemukan.");
        }
        std::thread::sleep(Duration::from_millis(3500));

        if s.password_visible() {
            log("[+] [Captcha] reCAPTCHA selesai! Halaman password terbuka.");
            return true;
        }
        if !s.challenge_open() {
            log("[+] [Captcha] Frame tantangan tertutup — reCAPTCHA berhasil diselesaikan!");
            let _ = eval_bool(&mut s.page, JS_CLICK_NEXT);
            std::thread::sleep(Duration::from_millis(1500));
            return true;
        }
        let err_msg = s
            .bframe_eval(
                "(() => { const el = document.querySelector('.rc-audiochallenge-error-message'); return el ? (el.innerText || '').toLowerCase() : ''; })()",
            )
            .and_then(|v| v.as_str().map(|x| x.to_string()))
            .unwrap_or_default();
        if ["multiple", "beberapa", "lainnya", "solve more", "invalid"]
            .iter()
            .any(|w| err_msg.contains(w))
        {
            log(&format!(
                "[!] [Captcha] Google meminta solusi audio tambahan ({}/5)...",
                inner + 1
            ));
            continue;
        }
    }
    false
}


/// Selesaikan reCAPTCHA (checkbox + audio challenge via Deepgram) di Chrome yang
/// dibuka dengan `--remote-debugging-port=<port>` (atau proses Chrome yang sudah
/// berjalan dengan port CDP lain — port dicari otomatis).
/// `prefer_job_id` dipakai untuk memilih tab login milik job ini (mis. "login-6").
pub fn solve_recaptcha(
    job_port: u16,
    prefer_job_id: &str,
    keys: &[String],
    log: &mut dyn FnMut(&str),
) -> bool {
    let (real_port, targets) = match connect_cdp(job_port, prefer_job_id) {
        Ok(x) => x,
        Err(e) => {
            log(&format!("[!] [Captcha] {e}"));
            return false;
        }
    };
    let Some(page_ws) = targets.page_ws.clone() else {
        log("[!] [Captcha] Tab login tidak ditemukan di CDP");
        return false;
    };
    let page = match CdpClient::connect_ws_url(&page_ws) {
        Ok(c) => c,
        Err(e) => {
            log(&format!("[!] [Captcha] Gagal konek WebSocket halaman: {e}"));
            return false;
        }
    };
    if real_port != job_port && job_port != 0 {
        log(&format!(
            "[*] [Captcha] CDP aktif di port {real_port} (flag port job {job_port} dipakai proses Chrome yang sudah berjalan)"
        ));
    }
    let mut s = RcSolver {
        port: real_port,
        prefer: prefer_job_id.to_string(),
        page,
    };

    for retry in 0..3 {
        if s.password_visible() {
            log("[+] [Captcha] Halaman password terdeteksi. Captcha selesai.");
            return true;
        }
        let t = s.targets();
        if t.anchor_ws.is_none() && !s.challenge_open() {
            log(&format!(
                "[!] [Captcha] Frame reCAPTCHA belum muncul (percobaan {}/3)...",
                retry + 1
            ));
            std::thread::sleep(Duration::from_millis(1000));
            continue;
        }

        if !s.challenge_open() {
            if click_anchor_checkbox(&mut s, log) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(3500));
            if s.password_visible() {
                log("[+] [Captcha] Halaman password terdeteksi. Captcha selesai.");
                return true;
            }
            if !s.challenge_open() {
                // Cek apakah langsung tercentang (green checkmark) tanpa challenge lanjutan
                let checked = s
                    .anchor_eval(JS_ANCHOR_STATE)
                    .and_then(|v| v.get("checked").and_then(Value::as_bool))
                    .unwrap_or(false);
                if checked {
                    log("[+] [Captcha] reCAPTCHA langsung tercentang (green checkmark)!");
                    let _ = eval_bool(&mut s.page, JS_CLICK_NEXT);
                    std::thread::sleep(Duration::from_millis(1500));
                    return true;
                }
                // Tunggu popup challenge hingga 4 detik
                let mut opened = false;
                for _ in 0..4 {
                    if s.challenge_open() {
                        opened = true;
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(1000));
                }
                if !opened {
                    log(&format!(
                        "[!] [Captcha] Checkbox belum tercentang / tantangan belum muncul (percobaan {}/3)...",
                        retry + 1
                    ));
                    continue;
                }
            }
        }

        if solve_audio_challenge(&mut s, keys, log) {
            return true;
        }
    }
    log("[x] [Captcha] Batas percobaan reCAPTCHA tercapai");
    false
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clean_transcript() {
        assert_eq!(clean_transcript("  He llo, wo-rld! 123 "), "He llo world 123");
        assert_eq!(clean_transcript("..."), "");
    }

    #[test]
    fn test_parse_deepgram_transcript() {
        let raw = r#"{"results":{"channels":[{"alternatives":[{"transcript":"hello world"}]}]}}"#;
        assert_eq!(
            parse_deepgram_transcript(raw).as_deref(),
            Some("hello world")
        );
        assert_eq!(
            parse_deepgram_transcript(r#"{"results":{"channels":[]}}"#),
            None
        );
    }

    #[test]
    fn test_ws_encode_frame_masks_payload() {
        let frame = ws_encode_frame(0x1, b"abc");
        assert_eq!(frame[0], 0x81);
        assert_eq!(frame[1], 0x80 | 3);
        let mask = &frame[2..6];
        let payload = &frame[6..];
        for (i, b) in payload.iter().enumerate() {
            assert_eq!((*b ^ mask[i % 4]) as char, b"abc"[i] as char);
        }
    }

    #[test]
    fn test_parse_targets_picks_job_tab_and_iframes() {
        let raw = r#"[
          {"type":"page","url":"https://accounts.google.com/v3/signin/identifier","webSocketDebuggerUrl":"ws://127.0.0.1:1/devtools/page/OLD"},
          {"type":"page","url":"https://accounts.google.com/v3/signin/challenge/recaptcha?continue=https%3A%2F%2Fmail.google.com%2Fmail%2F%3Fcb_login%3Dlogin-6","webSocketDebuggerUrl":"ws://127.0.0.1:1/devtools/page/NEW"},
          {"type":"iframe","url":"https://www.google.com/recaptcha/enterprise/anchor?ar=1&k=abc","webSocketDebuggerUrl":"ws://127.0.0.1:1/devtools/page/ANCHOR"},
          {"type":"iframe","url":"https://www.google.com/recaptcha/enterprise/bframe?hl=en&k=abc","webSocketDebuggerUrl":"ws://127.0.0.1:1/devtools/page/BFRAME"},
          {"type":"service_worker","url":"chrome-extension://x/background.js","webSocketDebuggerUrl":"ws://127.0.0.1:1/devtools/page/SW"}
        ]"#;
        let t = parse_targets(raw, "login-6");
        assert_eq!(
            t.page_ws.as_deref(),
            Some("ws://127.0.0.1:1/devtools/page/NEW")
        );
        assert_eq!(
            t.anchor_ws.as_deref(),
            Some("ws://127.0.0.1:1/devtools/page/ANCHOR")
        );
        assert_eq!(
            t.bframe_ws.as_deref(),
            Some("ws://127.0.0.1:1/devtools/page/BFRAME")
        );

        // Tanpa prefer job: tetap memilih tab accounts.google.com
        let t2 = parse_targets(raw, "");
        assert!(t2.page_ws.is_some());
        assert!(t2.anchor_ws.is_some());
    }

    #[test]
    fn test_deepgram_keys_keeps_backup_fallback() {
        let keys = deepgram_keys("");
        assert!(!keys.is_empty());
        assert!(keys.iter().any(|k| k == BACKUP_DEEPGRAM_KEYS[0]));
    }
}

