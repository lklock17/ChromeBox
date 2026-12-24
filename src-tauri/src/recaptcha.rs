//! Auto-solver reCAPTCHA (audio challenge) untuk auto-login ChromeBox.
//!
//! Diadaptasi dari `browser_login.py` (CaptchaSolver + Deepgram Nova-2 speech-to-text).
//! Karena auto-login ChromeBox menggerakkan Chrome asli via Windows UI Automation
//! (tanpa Playwright), solver ini terhubung ke Chrome lewat CDP (Chrome DevTools
//! Protocol) memakai WebSocket minimal berbasis `std::net::TcpStream`.

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const DEEPGRAM_URL: &str = "https://api.deepgram.com/v1/listen?model=nova-2&smart_format=true";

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

fn http_get_local(port: u16, path: &str) -> Result<String, String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .map_err(|e| format!("gagal konek CDP 127.0.0.1:{port}: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("gagal kirim request CDP: {e}"))?;
    let mut buf = Vec::new();
    stream
        .read_to_end(&mut buf)
        .map_err(|e| format!("gagal baca respons CDP: {e}"))?;
    let text = String::from_utf8_lossy(&buf).to_string();
    let Some(idx) = text.find("\r\n\r\n") else {
        return Err("respons HTTP CDP tidak valid".to_string());
    };
    let head = &text[..idx];
    let mut body = text[idx + 4..].to_string();
    let content_len = head.lines().find_map(|line| {
        let (k, v) = line.split_once(':')?;
        if k.trim().eq_ignore_ascii_case("content-length") {
            v.trim().parse::<usize>().ok()
        } else {
            None
        }
    });
    if let Some(cl) = content_len {
        if body.len() > cl {
            body.truncate(cl);
        }
    }
    Ok(body)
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

    /// Evaluasi JS di execution context (frame / isolated world) tertentu.
    pub fn eval(&mut self, ctx: i64, expr: &str) -> Result<Value, String> {
        let res = self.call(
            "Runtime.evaluate",
            json!({
                "expression": expr,
                "contextId": ctx,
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

fn eval_bool(cdp: &mut CdpClient, ctx: i64, js: &str) -> bool {
    cdp.eval(ctx, js)
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

fn eval_str(cdp: &mut CdpClient, ctx: i64, js: &str) -> String {
    cdp.eval(ctx, js)
        .ok()
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default()
}

fn eval_rect(cdp: &mut CdpClient, ctx: i64, js: &str) -> Option<Rect> {
    let val = cdp.eval(ctx, js).ok()?;
    let obj = val.as_object()?;
    Some(Rect {
        x: obj.get("x")?.as_f64()?,
        y: obj.get("y")?.as_f64()?,
        w: obj.get("w")?.as_f64()?,
        h: obj.get("h")?.as_f64()?,
    })
}

fn mouse_click(cdp: &mut CdpClient, x: f64, y: f64) {
    let _ = cdp.call(
        "Input.dispatchMouseEvent",
        json!({ "type": "mousePressed", "x": x, "y": y, "button": "left", "clickCount": 1 }),
    );
    let _ = cdp.call(
        "Input.dispatchMouseEvent",
        json!({ "type": "mouseReleased", "x": x, "y": y, "button": "left", "clickCount": 1 }),
    );
}


struct RcFrames {
    root_id: String,
    anchor_id: Option<String>,
    bframe_id: Option<String>,
}

fn rc_frames(cdp: &mut CdpClient) -> RcFrames {
    let mut out = RcFrames {
        root_id: String::new(),
        anchor_id: None,
        bframe_id: None,
    };
    let Ok(res) = cdp.call("Page.getFrameTree", json!({})) else {
        return out;
    };
    let tree = res.get("frameTree").cloned().unwrap_or(Value::Null);
    walk_frame_tree(&tree, &mut out, 0);
    out
}

fn walk_frame_tree(node: &Value, out: &mut RcFrames, depth: usize) {
    let Some(frame) = node.get("frame") else {
        return;
    };
    let id = frame
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let url = frame
        .get("url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_lowercase();
    if depth == 0 {
        out.root_id = id.clone();
    }
    if url.contains("recaptcha") && url.contains("anchor") {
        out.anchor_id = Some(id.clone());
    }
    if url.contains("bframe") {
        out.bframe_id = Some(id.clone());
    }
    if let Some(children) = node.get("childFrames").and_then(Value::as_array) {
        for child in children {
            walk_frame_tree(child, out, depth + 1);
        }
    }
}

fn create_world(cdp: &mut CdpClient, frame_id: &str) -> Option<i64> {
    if frame_id.is_empty() {
        return None;
    }
    let res = cdp
        .call(
            "Page.createIsolatedWorld",
            json!({
                "frameId": frame_id,
                "worldName": "chromebox_recaptcha",
                "grantUniveralAccess": true
            }),
        )
        .ok()?;
    res.get("executionContextId").and_then(Value::as_i64)
}

fn pick_page_ws_url(list_json: &str) -> Option<String> {
    let list: Value = serde_json::from_str(list_json.trim()).ok()?;
    let arr = list.as_array()?;
    let mut fallback: Option<String> = None;
    for item in arr {
        if item.get("type").and_then(Value::as_str) != Some("page") {
            continue;
        }
        let url = item.get("url").and_then(Value::as_str).unwrap_or("");
        let ws = item
            .get("webSocketDebuggerUrl")
            .and_then(Value::as_str)
            .unwrap_or("");
        if ws.is_empty() {
            continue;
        }
        let lc = url.to_lowercase();
        if lc.contains("accounts.google.com") || lc.contains("google.com") {
            return Some(ws.to_string());
        }
        if !lc.starts_with("devtools://") && fallback.is_none() {
            fallback = Some(ws.to_string());
        }
    }
    fallback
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
  return { found: r.width > 0 && r.height > 0, checked: checked };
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
// Solver utama (alur sama dengan browser_login.py: CaptchaSolver.solve)
// ---------------------------------------------------------------------------

fn connect_cdp(port: u16) -> Result<CdpClient, String> {
    let mut last_err = String::new();
    for _ in 0..20 {
        match http_get_local(port, "/json/list") {
            Ok(raw) => match pick_page_ws_url(&raw) {
                Some(ws) => match CdpClient::connect_ws_url(&ws) {
                    Ok(client) => return Ok(client),
                    Err(e) => last_err = e,
                },
                None => last_err = "Tab login tidak ditemukan di CDP".to_string(),
            },
            Err(e) => last_err = e,
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err(if last_err.is_empty() {
        "CDP Chrome tidak bisa dihubungi".to_string()
    } else {
        last_err
    })
}

fn password_visible_now(cdp: &mut CdpClient) -> bool {
    let frames = rc_frames(cdp);
    match create_world(cdp, &frames.root_id) {
        Some(ctx) => eval_bool(cdp, ctx, JS_PASSWORD_VISIBLE),
        None => false,
    }
}

/// Klik checkbox reCAPTCHA di frame anchor. Return `true` bila sudah tercentang
/// (langsung green checkmark) sehingga solver bisa lanjut.
fn click_anchor_checkbox(
    cdp: &mut CdpClient,
    frames: &RcFrames,
    root_ctx: i64,
    log: &mut dyn FnMut(&str),
) -> bool {
    let Some(anchor_id) = frames.anchor_id.clone() else {
        return false;
    };
    let Some(actx) = create_world(cdp, &anchor_id) else {
        return false;
    };
    let state = cdp.eval(actx, JS_ANCHOR_STATE).unwrap_or(Value::Null);
    if state.get("checked").and_then(Value::as_bool).unwrap_or(false) {
        log("[+] [Captcha] reCAPTCHA sudah tercentang.");
        let _ = eval_bool(cdp, root_ctx, JS_CLICK_NEXT);
        return true;
    }
    if !state.get("found").and_then(Value::as_bool).unwrap_or(false) {
        log("[!] [Captcha] Checkbox reCAPTCHA belum terlihat di halaman...");
        return false;
    }
    if let Some(rect) = eval_rect(cdp, root_ctx, JS_ANCHOR_IFRAME_RECT) {
        let x = rect.x + 28.0;
        let y = rect.y + rect.h / 2.0;
        mouse_click(cdp, x, y);
        log("[*] [Captcha] Mengklik checkbox reCAPTCHA via mouse...");
        return false;
    }
    if eval_bool(cdp, actx, JS_CLICK_CHECKBOX) {
        log("[*] [Captcha] Mengklik checkbox reCAPTCHA via JS...");
    } else {
        log("[!] [Captcha] Checkbox reCAPTCHA tidak bisa diklik");
    }
    false
}

fn wait_challenge_frame(cdp: &mut CdpClient) -> Option<i64> {
    for _ in 0..4 {
        let f = rc_frames(cdp);
        if let Some(fid) = f.bframe_id.clone() {
            if let Some(ctx) = create_world(cdp, &fid) {
                return Some(ctx);
            }
        }
        std::thread::sleep(Duration::from_millis(1000));
    }
    None
}


/// Selesaikan reCAPTCHA (checkbox + audio challenge via Deepgram) di Chrome yang
/// dibuka dengan `--remote-debugging-port=<port>`.
pub fn solve_recaptcha(port: u16, keys: &[String], log: &mut dyn FnMut(&str)) -> bool {
    if port == 0 {
        log("[!] [Captcha] Port CDP belum disetel untuk Chrome ini");
        return false;
    }
    let mut cdp = match connect_cdp(port) {
        Ok(c) => c,
        Err(e) => {
            log(&format!("[!] [Captcha] {e}"));
            return false;
        }
    };

    for retry in 0..3 {
        if password_visible_now(&mut cdp) {
            log("[+] [Captcha] Halaman password terdeteksi. Captcha selesai.");
            return true;
        }
        let frames = rc_frames(&mut cdp);
        let Some(root_ctx) = create_world(&mut cdp, &frames.root_id) else {
            std::thread::sleep(Duration::from_millis(800));
            continue;
        };
        let mut bframe_ctx = frames
            .bframe_id
            .clone()
            .and_then(|fid| create_world(&mut cdp, &fid));

        if bframe_ctx.is_none() {
            if frames.anchor_id.is_none() {
                log(&format!(
                    "[!] [Captcha] Frame reCAPTCHA belum muncul (percobaan {}/3)...",
                    retry + 1
                ));
                std::thread::sleep(Duration::from_millis(1200));
                continue;
            }
            if click_anchor_checkbox(&mut cdp, &frames, root_ctx, log) {
                std::thread::sleep(Duration::from_millis(1200));
                return true;
            }
            std::thread::sleep(Duration::from_millis(3500));
            if password_visible_now(&mut cdp) {
                log("[+] [Captcha] Halaman password terdeteksi. Captcha selesai.");
                return true;
            }

            let f2 = rc_frames(&mut cdp);
            if f2.bframe_id.is_none() {
                if let Some(aid) = f2.anchor_id.clone() {
                    if let Some(actx) = create_world(&mut cdp, &aid) {
                        let st = cdp.eval(actx, JS_ANCHOR_STATE).unwrap_or(Value::Null);
                        if st.get("checked").and_then(Value::as_bool).unwrap_or(false) {
                            log("[+] [Captcha] reCAPTCHA langsung tercentang (green checkmark)!");
                            if let Some(rctx) = create_world(&mut cdp, &f2.root_id) {
                                let _ = eval_bool(&mut cdp, rctx, JS_CLICK_NEXT);
                            }
                            std::thread::sleep(Duration::from_millis(1200));
                            return true;
                        }
                    }
                }
            }

            match wait_challenge_frame(&mut cdp) {
                Some(ctx) => bframe_ctx = Some(ctx),
                None => {
                    log(&format!(
                        "[!] [Captcha] Popup tantangan belum muncul (percobaan {}/3)...",
                        retry + 1
                    ));
                    continue;
                }
            }
        }

        if solve_audio_challenge(&mut cdp, bframe_ctx, keys, log) {
            return true;
        }
    }
    log("[x] [Captcha] Batas percobaan reCAPTCHA tercapai");
    false
}


/// Selesaikan audio challenge di frame bframe (klik tombol audio, unduh audio,
/// transkripsi Deepgram, isi jawaban, klik verify).
fn solve_audio_challenge(
    cdp: &mut CdpClient,
    initial_bframe_ctx: Option<i64>,
    keys: &[String],
    log: &mut dyn FnMut(&str),
) -> bool {
    let _ = initial_bframe_ctx;
    for inner in 0..5 {
        if password_visible_now(cdp) {
            log("[+] [Captcha] Halaman password terbuka. Captcha selesai.");
            return true;
        }
        let frames = rc_frames(cdp);
        let Some(bfid) = frames.bframe_id.clone() else {
            log("[+] [Captcha] Frame tantangan tertutup — reCAPTCHA selesai!");
            if let Some(rctx) = create_world(cdp, &frames.root_id) {
                let _ = eval_bool(cdp, rctx, JS_CLICK_NEXT);
            }
            std::thread::sleep(Duration::from_millis(1500));
            return true;
        };
        let Some(bctx) = create_world(cdp, &bfid) else {
            std::thread::sleep(Duration::from_millis(600));
            continue;
        };

        if !eval_bool(cdp, bctx, JS_AUDIO_INPUT_VISIBLE) {
            let mut clicked = false;
            let iframe_rect = create_world(cdp, &frames.root_id)
                .and_then(|rctx| eval_rect(cdp, rctx, JS_BFRAME_IFRAME_RECT));
            let btn_js = js_elem_rect(
                "#recaptcha-audio-button, .rc-button-audio, button[title*=\"audio\" i], [aria-label*=\"audio\" i]",
            );
            let btn_rect = eval_rect(cdp, bctx, &btn_js);
            if let (Some(ir), Some(br)) = (iframe_rect, btn_rect) {
                mouse_click(cdp, ir.x + br.x + br.w / 2.0, ir.y + br.y + br.h / 2.0);
                clicked = true;
                log("[*] [Captcha] Mengklik tombol audio challenge via mouse...");
            }
            if !clicked && eval_bool(cdp, bctx, JS_CLICK_AUDIO_BTN) {
                clicked = true;
                log("[*] [Captcha] Mengklik tombol audio challenge via JS...");
            }
            if clicked {
                std::thread::sleep(Duration::from_millis(2500));
            } else {
                log("[!] [Captcha] Tombol audio tidak terlihat di frame tantangan...");
                std::thread::sleep(Duration::from_millis(1500));
            }
        }

        let body = eval_str(
            cdp,
            bctx,
            "(() => document.body ? document.body.innerText.toLowerCase() : '')()",
        );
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

        let audio_url = eval_str(cdp, bctx, JS_AUDIO_URL);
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
        if !eval_bool(cdp, bctx, &fill_js) {
            log("[!] [Captcha] Kolom jawaban audio tidak ditemukan.");
        }
        std::thread::sleep(Duration::from_millis(3500));

        if password_visible_now(cdp) {
            log("[+] [Captcha] reCAPTCHA selesai! Halaman password terbuka.");
            return true;
        }
        let f2 = rc_frames(cdp);
        if f2.bframe_id.is_none() {
            log("[+] [Captcha] Frame tantangan tertutup — reCAPTCHA berhasil diselesaikan!");
            if let Some(rctx) = create_world(cdp, &f2.root_id) {
                let _ = eval_bool(cdp, rctx, JS_CLICK_NEXT);
            }
            std::thread::sleep(Duration::from_millis(1500));
            return true;
        }
        let err_msg = eval_str(
            cdp,
            bctx,
            "(() => { const el = document.querySelector('.rc-audiochallenge-error-message'); return el ? (el.innerText || '').toLowerCase() : ''; })()",
        );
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
    fn test_pick_page_ws_url_prefers_google_tab() {
        let raw = r#"[{"type":"page","url":"about:blank","webSocketDebuggerUrl":"ws://127.0.0.1:1/devtools/page/A"},{"type":"page","url":"https://accounts.google.com/ServiceLogin","webSocketDebuggerUrl":"ws://127.0.0.1:1/devtools/page/B"}]"#;
        assert_eq!(
            pick_page_ws_url(raw).as_deref(),
            Some("ws://127.0.0.1:1/devtools/page/B")
        );
    }

    #[test]
    fn test_deepgram_keys_keeps_backup_fallback() {
        let keys = deepgram_keys("");
        assert!(!keys.is_empty());
        assert!(keys.iter().any(|k| k == BACKUP_DEEPGRAM_KEYS[0]));
    }
}

