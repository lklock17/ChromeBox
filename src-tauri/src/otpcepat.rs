use crate::scanner::percent_encode_query;
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::process::Command;

const OTPCEPAT_API_BASE: &str = "https://otpcepat.org/api/handler_api.php";

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
fn curl_exe_path() -> &'static str {
    let sys_curl = std::path::Path::new(r"C:\Windows\System32\curl.exe");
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
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OtpCepatProfile {
    pub email: String,
    pub saldo: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OtpCepatCountry {
    pub country_id: String,
    pub country_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OtpCepatService {
    pub service_id: String,
    pub service_name: String,
    pub price: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OtpCepatOrder {
    pub order_id: String,
    pub number: String,
    pub price: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OtpCepatOrderStatus {
    pub order_id: String,
    pub number: String,
    pub service_name: String,
    pub status: String,
    pub sms: String,
    pub otp_code: String,
    pub received: bool,
}

fn json_status_ok(v: &Value) -> bool {
    match v.get("status") {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => s.trim().eq_ignore_ascii_case("true"),
        _ => false,
    }
}

fn json_val_to_string(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

fn api_error_msg(v: &Value) -> String {
    let msg = v
        .get("msg")
        .or_else(|| v.get("message"))
        .or_else(|| v.get("error"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if msg.is_empty() {
        "Permintaan ke OTPCepat gagal".to_string()
    } else {
        format!("OTPCepat: {msg}")
    }
}

fn parse_api_json(raw: &str) -> Result<Value, String> {
    let val: Value =
        serde_json::from_str(raw.trim()).map_err(|_| "Respons JSON OTPCepat tidak valid".to_string())?;
    if !json_status_ok(&val) {
        return Err(api_error_msg(&val));
    }
    Ok(val)
}

pub fn extract_sms_otp_code(sms: &str) -> String {
    let text = sms.trim();
    if text.is_empty() {
        return String::new();
    }

    // Pass 1: Google-style "G-436425" or "G 436425"
    let bytes = text.as_bytes();
    for i in 0..bytes.len() {
        let ch = bytes[i];
        if (ch == b'G' || ch == b'g')
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
            && i + 1 < bytes.len()
            && (bytes[i + 1] == b'-' || bytes[i + 1] == b' ')
        {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            let start = j;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            let len = j - start;
            if len == 6 {
                return text[start..j].to_string();
            }
        }
    }

    // Pass 2: standalone 6-digit token
    for raw_tok in text.split_whitespace() {
        let cleaned = raw_tok.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        if cleaned.len() == 6 && cleaned.chars().all(|c| c.is_ascii_digit()) {
            return cleaned.to_string();
        }
    }

    // Pass 3: standalone 4-8 digit token
    for raw_tok in text.split_whitespace() {
        let cleaned = raw_tok.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        if (4..=8).contains(&cleaned.len()) && cleaned.chars().all(|c| c.is_ascii_digit()) {
            return cleaned.to_string();
        }
    }

    String::new()
}

pub fn format_phone_for_google(number: &str) -> String {
    let mut digits = String::new();
    let trimmed = number.trim();
    let has_plus = trimmed.starts_with('+');
    for ch in trimmed.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        }
    }
    if digits.is_empty() {
        return String::new();
    }
    if has_plus {
        format!("+{digits}")
    } else if digits.starts_with('0') {
        digits
    } else {
        format!("+{digits}")
    }
}

fn is_order_received(status: &str, otp: &str) -> bool {
    if !otp.is_empty() {
        return true;
    }
    let st = status.trim().to_lowercase();
    st == "recieved" || st == "received" || st == "done"
}

pub fn parse_balance_json(raw: &str) -> Result<OtpCepatProfile, String> {
    let val = parse_api_json(raw)?;
    let data = val.get("data").unwrap_or(&val);
    Ok(OtpCepatProfile {
        email: json_val_to_string(data.get("email")),
        saldo: json_val_to_string(data.get("saldo")),
    })
}

pub fn parse_countries_json(raw: &str) -> Result<Vec<OtpCepatCountry>, String> {
    let val = parse_api_json(raw)?;
    let arr = val
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let country_id = json_val_to_string(item.get("countryID").or_else(|| item.get("id")));
        let country_name =
            json_val_to_string(item.get("countryName").or_else(|| item.get("name")));
        if !country_id.is_empty() && !country_name.is_empty() {
            out.push(OtpCepatCountry {
                country_id,
                country_name,
            });
        }
    }
    Ok(out)
}

pub fn parse_operators_json(raw: &str) -> Result<Vec<String>, String> {
    let val = parse_api_json(raw)?;
    let arr = val
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let out = arr
        .into_iter()
        .map(|v| json_val_to_string(Some(&v)))
        .filter(|s| !s.is_empty())
        .collect();
    Ok(out)
}

pub fn parse_services_json(raw: &str) -> Result<Vec<OtpCepatService>, String> {
    let val = parse_api_json(raw)?;
    let arr = val
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let service_id = json_val_to_string(item.get("serviceID").or_else(|| item.get("id")));
        let service_name =
            json_val_to_string(item.get("serviceName").or_else(|| item.get("name")));
        let price = json_val_to_string(item.get("price"));
        if !service_id.is_empty() && !service_name.is_empty() {
            out.push(OtpCepatService {
                service_id,
                service_name,
                price,
            });
        }
    }
    Ok(out)
}

pub fn parse_order_json(raw: &str) -> Result<OtpCepatOrder, String> {
    let val = parse_api_json(raw)?;
    let data = val.get("data").unwrap_or(&val);
    let order_id = json_val_to_string(data.get("order_id"));
    let number = json_val_to_string(data.get("number"));
    if order_id.is_empty() || number.is_empty() {
        return Err("OTPCepat tidak mengembalikan order_id / nomor HP".to_string());
    }
    Ok(OtpCepatOrder {
        order_id,
        number,
        price: json_val_to_string(data.get("price")),
        status: json_val_to_string(data.get("status")),
    })
}

pub fn parse_status_json(raw: &str) -> Result<OtpCepatOrderStatus, String> {
    let val = parse_api_json(raw)?;
    let data = val.get("data").unwrap_or(&val);
    let order_id = json_val_to_string(data.get("order_id"));
    let number = json_val_to_string(data.get("number"));
    let service_name = json_val_to_string(data.get("serviceName"));
    let status = json_val_to_string(data.get("status"));
    let sms_raw = json_val_to_string(data.get("sms"));
    let sms = if sms_raw.eq_ignore_ascii_case("null") || sms_raw.eq_ignore_ascii_case("text_sms") {
        String::new()
    } else {
        sms_raw
    };
    let otp_code = extract_sms_otp_code(&sms);
    let received = is_order_received(&status, &otp_code);
    Ok(OtpCepatOrderStatus {
        order_id,
        number,
        service_name,
        status,
        sms,
        otp_code,
        received,
    })
}

fn otpcepat_get(api_key: &str, params: &[(&str, &str)], timeout_secs: u32) -> Result<String, String> {
    let key = api_key.trim();
    if key.is_empty() {
        return Err("API Key OTPCepat belum diisi di Pengaturan → SMS OTP".to_string());
    }
    let mut url = format!(
        "{OTPCEPAT_API_BASE}?api_key={}",
        percent_encode_query(key)
    );
    for (k, v) in params {
        url.push('&');
        url.push_str(k);
        url.push('=');
        url.push_str(&percent_encode_query(v));
    }

    let mut cmd = Command::new(curl_exe_path());
    apply_no_window(&mut cmd);
    cmd.arg("-sS")
        .arg("--max-time")
        .arg(timeout_secs.to_string())
        .arg("-A")
        .arg("ChromeBox/1.4")
        .arg("-w")
        .arg("\n__CB_HTTP__:%{http_code}")
        .arg(&url);

    let out = cmd
        .output()
        .map_err(|_| "Gagal menjalankan curl untuk OTPCepat API".to_string())?;
    if !out.status.success() {
        return Err("Gagal menghubungi server OTPCepat API".to_string());
    }

    let raw = String::from_utf8_lossy(&out.stdout).to_string();
    let marker = "\n__CB_HTTP__:";
    let (http_code, body) = if let Some(idx) = raw.rfind(marker) {
        let code = raw[idx + marker.len()..].trim().parse::<u16>().unwrap_or(0);
        (code, raw[..idx].to_string())
    } else {
        (0, raw)
    };
    if http_code == 403 {
        return Err("OTPCepat memblokir permintaan (HTTP 403). Coba lagi nanti atau cek API Key.".to_string());
    }
    if http_code >= 500 {
        return Err(format!("Server OTPCepat sedang bermasalah (HTTP {http_code})"));
    }
    Ok(body)
}

pub fn otpcepat_get_balance(api_key: &str) -> Result<OtpCepatProfile, String> {
    let body = otpcepat_get(api_key, &[("action", "getBalance")], 15)?;
    parse_balance_json(&body)
}

pub fn otpcepat_get_countries(api_key: &str) -> Result<Vec<OtpCepatCountry>, String> {
    let body = otpcepat_get(api_key, &[("action", "getCountries")], 20)?;
    parse_countries_json(&body)
}

pub fn otpcepat_get_operators(api_key: &str, country_id: &str) -> Result<Vec<String>, String> {
    let cid = country_id.trim();
    if cid.is_empty() {
        return Err("country_id OTPCepat kosong".to_string());
    }
    let body = otpcepat_get(
        api_key,
        &[("action", "getOperators"), ("country_id", cid)],
        15,
    )?;
    parse_operators_json(&body)
}

pub fn otpcepat_get_services(
    api_key: &str,
    country_id: &str,
) -> Result<Vec<OtpCepatService>, String> {
    let cid = country_id.trim();
    if cid.is_empty() {
        return Err("country_id OTPCepat kosong".to_string());
    }
    let body = otpcepat_get(
        api_key,
        &[("action", "getServices"), ("country_id", cid)],
        20,
    )?;
    parse_services_json(&body)
}

pub fn otpcepat_get_special_services(api_key: &str) -> Result<Vec<OtpCepatService>, String> {
    let body = otpcepat_get(api_key, &[("action", "getSpecialServices")], 20)?;
    parse_services_json(&body)
}

pub fn otpcepat_create_order(
    api_key: &str,
    country_id: &str,
    service_id: &str,
    operator_id: &str,
) -> Result<OtpCepatOrder, String> {
    let cid = country_id.trim();
    let sid = service_id.trim();
    let oid = if operator_id.trim().is_empty() {
        "random"
    } else {
        operator_id.trim()
    };
    if cid.is_empty() || sid.is_empty() {
        return Err("Pilih Negara & Layanan di Pengaturan → SMS OTP terlebih dahulu".to_string());
    }
    let body = otpcepat_get(
        api_key,
        &[
            ("action", "get_order"),
            ("operator_id", oid),
            ("service_id", sid),
            ("country_id", cid),
        ],
        20,
    )?;
    parse_order_json(&body)
}

pub fn otpcepat_get_status(api_key: &str, order_id: &str) -> Result<OtpCepatOrderStatus, String> {
    let oid = order_id.trim();
    if oid.is_empty() {
        return Err("order_id kosong".to_string());
    }
    let body = otpcepat_get(api_key, &[("action", "get_status"), ("order_id", oid)], 15)?;
    parse_status_json(&body)
}

pub fn otpcepat_set_status(api_key: &str, order_id: &str, status_code: u8) -> Result<String, String> {
    let oid = order_id.trim();
    if oid.is_empty() {
        return Err("order_id kosong".to_string());
    }
    if !matches!(status_code, 2 | 3 | 4) {
        return Err("Kode status OTPCepat harus 2 (Cancel), 3 (Resend), atau 4 (Finish)".to_string());
    }
    let st = status_code.to_string();
    let body = otpcepat_get(
        api_key,
        &[("action", "set_status"), ("order_id", oid), ("status", &st)],
        15,
    )?;
    let val = parse_api_json(&body)?;
    Ok(json_val_to_string(val.get("msg")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_otpcepat_json_parsing_and_quirks() {
        let bal = parse_balance_json(
            r#"{"status":"true","data":{"email":"demo@example.com","saldo":"15000"}}"#,
        )
        .expect("balance parse");
        assert_eq!(bal.email, "demo@example.com");
        assert_eq!(bal.saldo, "15000");

        let countries = parse_countries_json(
            r#"{"status":"true","data":[{"countryID":"6","countryName":"Indonesia"},{"countryID":"0","countryName":"Russia"}]}"#,
        )
        .expect("countries parse");
        assert_eq!(countries.len(), 2);
        assert_eq!(countries[0].country_id, "6");

        let ops = parse_operators_json(
            r#"{"status":"true","countryID":"6","data":["random","telkomsel","indosat"]}"#,
        )
        .expect("ops parse");
        assert_eq!(ops, vec!["random", "telkomsel", "indosat"]);

        let svcs = parse_services_json(
            r#"{"status":"true","countryID":"6","data":[{"serviceID":"2","serviceName":"Gmail/Youtube","price":"950"}]}"#,
        )
        .expect("services parse");
        assert_eq!(svcs.len(), 1);
        assert_eq!(svcs[0].service_name, "Gmail/Youtube");
        assert_eq!(svcs[0].price, "950");

        let promo_svcs = parse_services_json(
            r#"{"status":true,"data":[{"serviceID":"161","serviceName":"Gmail/Youtube Special","price":"1250"}]}"#,
        )
        .expect("special services parse");
        assert_eq!(promo_svcs.len(), 1);
        assert_eq!(promo_svcs[0].service_id, "161");
        assert_eq!(promo_svcs[0].service_name, "Gmail/Youtube Special");
        assert_eq!(promo_svcs[0].price, "1250");

        // Boolean true status on get_order
        let ord = parse_order_json(
            r#"{"status":true,"data":{"order_id":"ord-123","number":"6281234567890","price":950,"status":"Waiting SMS"}}"#,
        )
        .expect("order parse");
        assert_eq!(ord.order_id, "ord-123");
        assert_eq!(ord.price, "950");

        // Misspelled "Recieved" status from API docs
        let st = parse_status_json(
            r#"{"status":"true","data":{"order_id":"ord-123","number":"6281234567890","serviceName":"Gmail/Youtube","status":"Recieved","sms":"G-436425 is your Google verification code."}}"#,
        )
        .expect("status parse");
        assert!(st.received);
        assert_eq!(st.otp_code, "436425");

        let st_wait = parse_status_json(
            r#"{"status":"true","data":{"order_id":"ord-123","number":"6281234567890","serviceName":"Gmail/Youtube","status":"Waiting SMS","sms":"text_sms"}}"#,
        )
        .expect("waiting status parse");
        assert!(!st_wait.received);
        assert!(st_wait.sms.is_empty());

        let err1 = parse_order_json(r#"{"status":"false","msg":"NO BALANCE"}"#).unwrap_err();
        assert!(err1.contains("NO BALANCE"));
        let err2 =
            parse_balance_json(r#"{"status":"false","msg":"You don't have Access!"}"#).unwrap_err();
        assert!(err2.contains("Access"));
    }

    #[test]
    fn test_extract_sms_otp_code_and_phone_format() {
        assert_eq!(
            extract_sms_otp_code("G-436425 is your Google verification code."),
            "436425"
        );
        assert_eq!(extract_sms_otp_code("Kode verifikasi Anda: 918273."), "918273");
        assert_eq!(extract_sms_otp_code("G 123456 adalah kode Google"), "123456");
        assert_eq!(extract_sms_otp_code("Your OTP is 4821"), "4821");
        assert_eq!(extract_sms_otp_code(""), "");

        assert_eq!(format_phone_for_google("628123456789"), "+628123456789");
        assert_eq!(format_phone_for_google("+62 812-3456-789"), "+628123456789");
        assert_eq!(format_phone_for_google("0852-2017-6614"), "085220176614");
    }
}
