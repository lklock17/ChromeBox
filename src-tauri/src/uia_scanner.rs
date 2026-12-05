use crate::scanner::ScannerState;
#[cfg(windows)]
use crate::scanner::ActiveScanJob;
#[cfg(windows)]
use std::collections::HashMap;
#[cfg(windows)]
use std::mem::ManuallyDrop;
use std::sync::Arc;
#[cfg(windows)]
use std::thread;
#[cfg(windows)]
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
#[cfg(windows)]
use windows::core::BSTR;
#[cfg(windows)]
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
#[cfg(windows)]
use windows::Win32::System::Variant::{
    VariantClear, VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_BSTR, VT_I4,
};
#[cfg(windows)]
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationCondition, IUIAutomationElement,
    IUIAutomationInvokePattern, IUIAutomationSelectionItemPattern, IUIAutomationTogglePattern,
    IUIAutomationValuePattern, IUIAutomationWindowPattern, ToggleState_On, TreeScope_Children,
    TreeScope_Descendants, UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId,
    UIA_ClassNamePropertyId, UIA_ControlTypePropertyId, UIA_DocumentControlTypeId,
    UIA_EditControlTypeId, UIA_InvokePatternId, UIA_SelectionItemPatternId,
    UIA_TabItemControlTypeId, UIA_TextControlTypeId, UIA_TogglePatternId, UIA_ValuePatternId,
    UIA_WindowPatternId,
};

#[cfg(windows)]
const UIA_CLOSE_BEFORE_TIMEOUT_SECS: u64 = 22;

#[cfg(windows)]
fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(windows)]
struct OwnedVariant(VARIANT);

#[cfg(windows)]
impl OwnedVariant {
    fn from_i32(val: i32) -> Self {
        Self(VARIANT {
            Anonymous: VARIANT_0 {
                Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                    vt: VT_I4,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: VARIANT_0_0_0 { lVal: val },
                }),
            },
        })
    }

    fn from_str(val: &str) -> Self {
        Self(VARIANT {
            Anonymous: VARIANT_0 {
                Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                    vt: VT_BSTR,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: VARIANT_0_0_0 {
                        bstrVal: ManuallyDrop::new(BSTR::from(val)),
                    },
                }),
            },
        })
    }

    fn as_ref(&self) -> &VARIANT {
        &self.0
    }
}

#[cfg(windows)]
impl Drop for OwnedVariant {
    fn drop(&mut self) {
        unsafe {
            let _ = VariantClear(&mut self.0);
        }
    }
}

#[cfg(windows)]
struct UiaConditions {
    chrome_win: IUIAutomationCondition,
    edit: IUIAutomationCondition,
    doc: IUIAutomationCondition,
    text: IUIAutomationCondition,
    checkbox: IUIAutomationCondition,
    button: IUIAutomationCondition,
    tab_item: IUIAutomationCondition,
}

#[cfg(windows)]
impl UiaConditions {
    unsafe fn new(uia: &IUIAutomation) -> Result<Self, String> {
        let v_cls = OwnedVariant::from_str("Chrome_WidgetWin_1");
        let v_edit = OwnedVariant::from_i32(UIA_EditControlTypeId.0);
        let v_doc = OwnedVariant::from_i32(UIA_DocumentControlTypeId.0);
        let v_text = OwnedVariant::from_i32(UIA_TextControlTypeId.0);
        let v_cb = OwnedVariant::from_i32(UIA_CheckBoxControlTypeId.0);
        let v_btn = OwnedVariant::from_i32(UIA_ButtonControlTypeId.0);
        let v_tab = OwnedVariant::from_i32(UIA_TabItemControlTypeId.0);

        Ok(Self {
            chrome_win: uia
                .CreatePropertyCondition(UIA_ClassNamePropertyId, v_cls.as_ref())
                .map_err(|e| e.to_string())?,
            edit: uia
                .CreatePropertyCondition(UIA_ControlTypePropertyId, v_edit.as_ref())
                .map_err(|e| e.to_string())?,
            doc: uia
                .CreatePropertyCondition(UIA_ControlTypePropertyId, v_doc.as_ref())
                .map_err(|e| e.to_string())?,
            text: uia
                .CreatePropertyCondition(UIA_ControlTypePropertyId, v_text.as_ref())
                .map_err(|e| e.to_string())?,
            checkbox: uia
                .CreatePropertyCondition(UIA_ControlTypePropertyId, v_cb.as_ref())
                .map_err(|e| e.to_string())?,
            button: uia
                .CreatePropertyCondition(UIA_ControlTypePropertyId, v_btn.as_ref())
                .map_err(|e| e.to_string())?,
            tab_item: uia
                .CreatePropertyCondition(UIA_ControlTypePropertyId, v_tab.as_ref())
                .map_err(|e| e.to_string())?,
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum PageClass {
    Active,
    SuspendedAppealed,
    SuspendedForm,
    SignInPrompt,
    Unknown,
}

pub fn classify_appeal_text(text_lc: &str) -> PageClass {
    if text_lc.len() < 12 {
        return PageClass::Unknown;
    }

    if text_lc.contains("has not been suspended on this account")
        || text_lc.contains("has not been suspended")
        || text_lc.contains("not been suspended")
        || text_lc.contains("your antigravity access is active")
        || text_lc.contains("access to antigravity is active")
        || text_lc.contains("antigravity access is active")
        || text_lc.contains("is active on this account")
        || (text_lc.contains("antigravity") && text_lc.contains("no action is needed"))
        || text_lc.contains("access has been restored")
        || text_lc.contains("has been reactivated")
    {
        return PageClass::Active;
    }

    if text_lc.contains("appeal has been submitted")
        || text_lc.contains("appeal submitted")
        || text_lc.contains("already submitted")
        || text_lc.contains("appeal is under review")
        || text_lc.contains("we have received your appeal")
        || text_lc.contains("thank you for submitting")
    {
        return PageClass::SuspendedAppealed;
    }

    if text_lc.contains("has been temporarily suspended")
        || text_lc.contains("temporarily suspended due to violating")
        || text_lc.contains("access to antigravity has been suspended")
        || (text_lc.contains("submit appeal") && text_lc.contains("suspended"))
    {
        return PageClass::SuspendedForm;
    }

    // Account is not signed into Antigravity / Google session ("Welcome to Antigravity" + "Sign in")
    if text_lc.contains("welcome to antigravity")
        && (text_lc.contains("sign in") || text_lc.contains("log in"))
    {
        return PageClass::SignInPrompt;
    }

    PageClass::Unknown
}

pub fn extract_query_param(url: &str, key: &str) -> Option<String> {
    let query = url.split('?').nth(1)?.split('#').next()?;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k.eq_ignore_ascii_case(key) && !v.is_empty() {
                return Some(percent_decode_simple(v));
            }
        }
    }
    None
}

fn percent_decode_simple(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(windows)]
mod win_uia_engine {
    use super::*;

    pub(super) unsafe fn read_window_url(
    win: &IUIAutomationElement,
    doc: Option<&IUIAutomationElement>,
    conds: &UiaConditions,
) -> String {
    // 1. Prefer Document's own ValuePattern (Chromium exposes full GURL reliably here)
    if let Some(d) = doc {
        if let Ok(vp) = d.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) {
            if let Ok(val) = vp.CurrentValue() {
                let s = val.to_string();
                if s.contains("antigravity.google.com")
                    || s.contains("accounts.google.com")
                    || s.contains("cb_job=")
                {
                    return s;
                }
            }
        }
    }

    // 2. Fallback to Chrome Address Bar Edit control
    let Ok(edits) = win.FindAll(TreeScope_Descendants, &conds.edit) else {
        return String::new();
    };
    let Ok(count) = edits.Length() else {
        return String::new();
    };
    for i in 0..count.min(20) {
        let Ok(ed) = edits.GetElement(i) else {
            continue;
        };
        let Ok(vp) = ed.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) else {
            continue;
        };
        let Ok(val) = vp.CurrentValue() else {
            continue;
        };
        let s = val.to_string();
        if s.contains("antigravity.google.com")
            || s.contains("accounts.google.com")
            || s.contains("cb_job=")
        {
            return s;
        }
    }
    String::new()
}

unsafe fn read_window_button_names(win: &IUIAutomationElement, conds: &UiaConditions) -> Vec<String> {
    let mut names = Vec::new();
    let Ok(btns) = win.FindAll(TreeScope_Descendants, &conds.button) else {
        return names;
    };
    let Ok(count) = btns.Length() else {
        return names;
    };
    let cap = count.min(220);
    for i in 0..cap {
        if let Ok(btn) = btns.GetElement(i) {
            if let Ok(name) = btn.CurrentName() {
                let s = name.to_string();
                if !s.trim().is_empty() {
                    names.push(s);
                }
            }
        }
    }
    names
}

unsafe fn read_document_text(doc: &IUIAutomationElement, conds: &UiaConditions) -> String {
    let mut parts = Vec::new();
    if let Ok(texts) = doc.FindAll(TreeScope_Descendants, &conds.text) {
        if let Ok(count) = texts.Length() {
            for i in 0..count.min(80) {
                if let Ok(el) = texts.GetElement(i) {
                    if let Ok(name) = el.CurrentName() {
                        let s = name.to_string();
                        if !s.trim().is_empty() {
                            parts.push(s);
                        }
                    }
                }
            }
        }
    }
    if let Ok(btns) = doc.FindAll(TreeScope_Descendants, &conds.button) {
        if let Ok(count) = btns.Length() {
            for i in 0..count.min(25) {
                if let Ok(el) = btns.GetElement(i) {
                    if let Ok(name) = el.CurrentName() {
                        let s = name.to_string();
                        if !s.trim().is_empty() {
                            parts.push(s);
                        }
                    }
                }
            }
        }
    }
    parts.join("\n").to_lowercase()
}

unsafe fn find_submit_appeal_button(
    doc: &IUIAutomationElement,
    conds: &UiaConditions,
) -> Option<IUIAutomationElement> {
    let btns = doc.FindAll(TreeScope_Descendants, &conds.button).ok()?;
    let count = btns.Length().ok()?;
    for i in 0..count.min(30) {
        if let Ok(btn) = btns.GetElement(i) {
            if let Ok(name) = btn.CurrentName() {
                if name.to_string().to_lowercase().contains("submit appeal") {
                    return Some(btn);
                }
            }
        }
    }
    None
}

unsafe fn try_toggle_agree_and_submit(
    doc: &IUIAutomationElement,
    conds: &UiaConditions,
) -> bool {
    if let Ok(cbs) = doc.FindAll(TreeScope_Descendants, &conds.checkbox) {
        if let Ok(count) = cbs.Length() {
            for i in 0..count.min(5) {
                if let Ok(cb) = cbs.GetElement(i) {
                    if let Ok(tp) =
                        cb.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                    {
                        let state = tp.CurrentToggleState().ok();
                        if state != Some(ToggleState_On) {
                            let _ = tp.Toggle();
                            thread::sleep(Duration::from_millis(160));
                        }
                        break;
                    } else if let Ok(ip) =
                        cb.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                    {
                        let _ = ip.Invoke();
                        thread::sleep(Duration::from_millis(160));
                        break;
                    }
                }
            }
        }
    }

    for _ in 0..10 {
        if let Some(btn) = find_submit_appeal_button(doc, conds) {
            let enabled = btn.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(false);
            if enabled {
                if let Ok(ip) =
                    btn.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                {
                    if ip.Invoke().is_ok() {
                        return true;
                    }
                }
            }
        }
        thread::sleep(Duration::from_millis(120));
    }

    false
}

unsafe fn invoke_tab_close_button(tab: &IUIAutomationElement, conds: &UiaConditions) -> bool {
    let Ok(btns) = tab.FindAll(TreeScope_Descendants, &conds.button) else {
        return false;
    };
    let Ok(count) = btns.Length() else {
        return false;
    };
    if count == 0 {
        return false;
    }

    let mut preferred: Option<IUIAutomationElement> = None;
    let mut last_btn: Option<IUIAutomationElement> = None;
    for i in 0..count {
        if let Ok(b) = btns.GetElement(i) {
            let nm = b
                .CurrentName()
                .map(|s| s.to_string().to_lowercase())
                .unwrap_or_default();
            if nm.contains("close") || nm.contains("tutup") {
                preferred = Some(b.clone());
            }
            last_btn = Some(b);
        }
    }

    let Some(close_btn) = preferred.or(last_btn) else {
        return false;
    };
    let Ok(ip) = close_btn.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
    else {
        return false;
    };
    ip.Invoke().is_ok()
}

unsafe fn close_active_scan_tab(win: &IUIAutomationElement, conds: &UiaConditions) -> bool {
    let Ok(tabs) = win.FindAll(TreeScope_Descendants, &conds.tab_item) else {
        // Fallback: if no tab strip found at all, try WindowPattern Close
        if let Ok(wp) = win.GetCurrentPatternAs::<IUIAutomationWindowPattern>(UIA_WindowPatternId) {
            return wp.Close().is_ok();
        }
        return false;
    };
    let Ok(count) = tabs.Length() else {
        return false;
    };

    // Single-tab window (profile was NOT open previously): close tab and verify window closes
    if count <= 1 {
        if count == 1 {
            if let Ok(only_tab) = tabs.GetElement(0) {
                let _ = invoke_tab_close_button(&only_tab, conds);
                thread::sleep(Duration::from_millis(100));
            }
        }
        // If window is still alive (e.g. bubble stole focus), close cleanly via WindowPattern
        if win.CurrentName().is_ok() {
            if let Ok(wp) =
                win.GetCurrentPatternAs::<IUIAutomationWindowPattern>(UIA_WindowPatternId)
            {
                let _ = wp.Close();
            }
        }
        return true;
    }

    // Multi-tab window (profile WAS already open): NEVER close whole window — close ONLY the scan tab
    let mut selected_tab: Option<IUIAutomationElement> = None;
    let mut named_appeal_tab: Option<IUIAutomationElement> = None;

    for i in 0..count {
        let Ok(tab) = tabs.GetElement(i) else {
            continue;
        };
        let is_selected = tab
            .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
            .ok()
            .and_then(|p| p.CurrentIsSelected().ok())
            .map(|b| b.as_bool())
            .unwrap_or(false);

        let tname = tab
            .CurrentName()
            .map(|b| b.to_string().to_lowercase())
            .unwrap_or_default();

        let looks_like_scan = tname.contains("antigravity")
            || tname.contains("reactivate")
            || tname.contains("appeal")
            || tname.contains("sign in");

        if is_selected {
            selected_tab = Some(tab.clone());
            if looks_like_scan {
                break;
            }
        }
        if looks_like_scan && named_appeal_tab.is_none() {
            named_appeal_tab = Some(tab);
        }
    }

    let Some(target_tab) = selected_tab.or(named_appeal_tab) else {
        return false;
    };

    // Ensure the target tab is selected so Chrome renders its Close button even with many open tabs
    if let Ok(sel) =
        target_tab.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
    {
        if !sel
            .CurrentIsSelected()
            .map(|b| b.as_bool())
            .unwrap_or(false)
        {
            let _ = sel.Select();
            thread::sleep(Duration::from_millis(70));
        }
    }

    if invoke_tab_close_button(&target_tab, conds) {
        return true;
    }

    thread::sleep(Duration::from_millis(100));
    invoke_tab_close_button(&target_tab, conds)
}

fn match_window_to_job(
    hwnd: isize,
    url: &str,
    win_title: &str,
    btn_names: &[String],
    active_jobs: &[ActiveScanJob],
    hwnd_to_job: &HashMap<isize, String>,
) -> Option<ActiveScanJob> {
    // 1. Exact cb_job param in URL
    if let Some(jid) = extract_query_param(url, "cb_job") {
        if let Some(job) = active_jobs.iter().find(|j| j.job_id == jid) {
            return Some(job.clone());
        }
    }

    // 2. Cached HWND -> job_id captured before redirect stripped cb_job
    if let Some(cached_jid) = hwnd_to_job.get(&hwnd) {
        if let Some(job) = active_jobs.iter().find(|j| &j.job_id == cached_jid) {
            return Some(job.clone());
        }
    }

    // 3. Match email in URL authuser=<email> or toolbar/Google Account buttons
    if let Some(auth_val) = extract_query_param(url, "authuser") {
        if auth_val.contains('@') {
            let em_lc = auth_val.trim().to_lowercase();
            if let Some(job) = active_jobs
                .iter()
                .find(|j| j.email.trim().to_lowercase() == em_lc)
            {
                return Some(job.clone());
            }
        }
    }

    let btns_lc: Vec<String> = btn_names.iter().map(|s| s.to_lowercase()).collect();
    for job in active_jobs {
        if !job.email.is_empty() {
            let em_lc = job.email.to_lowercase();
            if btns_lc.iter().any(|b| b.contains(&em_lc)) {
                return Some(job.clone());
            }
        }
    }

    // 4. Match Chrome profile name in Chrome toolbar Profile Avatar button or window title
    let title_lc = win_title.to_lowercase();
    let url_authuser = extract_query_param(url, "authuser").and_then(|v| v.parse::<u32>().ok());
    let mut profile_matches: Vec<&ActiveScanJob> = Vec::new();
    for job in active_jobs {
        let p_raw = job.raw_profile_name.trim().to_lowercase();
        let p_disp = job.profile_name.trim().to_lowercase();
        let matched_btn = (!p_raw.is_empty()
            && btns_lc.iter().any(|b| b == &p_raw || b.contains(&p_raw)))
            || (!p_disp.is_empty() && btns_lc.iter().any(|b| b == &p_disp));
        let matched_title = !p_raw.is_empty() && title_lc.ends_with(&p_raw);
        if matched_btn || matched_title {
            profile_matches.push(job);
        }
    }
    if profile_matches.len() == 1 {
        return Some(profile_matches[0].clone());
    }
    if let Some(au) = url_authuser {
        if let Some(job) = profile_matches.into_iter().find(|j| j.authuser == Some(au)) {
            return Some(job.clone());
        }
    }

    // 5. Fallback if only one active job exists and window is clearly on appeal page
    if active_jobs.len() == 1
        && (url.contains("antigravity.google.com/appeal") || title_lc.contains("antigravity"))
    {
        return Some(active_jobs[0].clone());
    }

    None
}

pub fn spawn_uia_watcher(scanner: Arc<ScannerState>) {
    thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(uia) =
            CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
        else {
            return;
        };
        let Ok(conds) = UiaConditions::new(&uia) else {
            return;
        };

        let mut hwnd_to_job: HashMap<isize, String> = HashMap::new();
        let mut login_seen_at: HashMap<String, Instant> = HashMap::new();
        let mut appeal_clicked_at: HashMap<String, Instant> = HashMap::new();
        let mut form_missing_at: HashMap<String, Instant> = HashMap::new();

        loop {
            let active_jobs = scanner.active_jobs_snapshot();
            if active_jobs.is_empty() {
                hwnd_to_job.clear();
                login_seen_at.clear();
                appeal_clicked_at.clear();
                form_missing_at.clear();
                thread::sleep(Duration::from_millis(320));
                continue;
            }

            let active_ids: Vec<&str> = active_jobs.iter().map(|j| j.job_id.as_str()).collect();
            hwnd_to_job.retain(|_, jid| active_ids.contains(&jid.as_str()));
            login_seen_at.retain(|jid, _| active_ids.contains(&jid.as_str()));
            appeal_clicked_at.retain(|jid, _| active_ids.contains(&jid.as_str()));
            form_missing_at.retain(|jid, _| active_ids.contains(&jid.as_str()));

            let Ok(root) = uia.GetRootElement() else {
                thread::sleep(Duration::from_millis(280));
                continue;
            };
            let Ok(wins) = root.FindAll(TreeScope_Children, &conds.chrome_win) else {
                thread::sleep(Duration::from_millis(280));
                continue;
            };
            let Ok(win_count) = wins.Length() else {
                thread::sleep(Duration::from_millis(280));
                continue;
            };

            let now_secs = now_unix_secs();

            for i in 0..win_count {
                let Ok(win) = wins.GetElement(i) else {
                    continue;
                };
                let hwnd = win
                    .CurrentNativeWindowHandle()
                    .map(|h| h.0 as isize)
                    .unwrap_or(0);
                if hwnd == 0 {
                    continue;
                }

                let win_title = win
                    .CurrentName()
                    .map(|b| b.to_string())
                    .unwrap_or_default();
                let doc_opt = win.FindFirst(TreeScope_Descendants, &conds.doc).ok();
                let url = read_window_url(&win, doc_opt.as_ref(), &conds);

                let relevant = !url.is_empty()
                    || hwnd_to_job.contains_key(&hwnd)
                    || win_title.to_lowercase().contains("antigravity")
                    || win_title.to_lowercase().contains("reactivate");
                if !relevant {
                    continue;
                }

                if let Some(jid) = extract_query_param(&url, "cb_job") {
                    if !active_ids.contains(&jid.as_str()) {
                        // Orphan scan tab from an already-finished/timed-out ChromeBox job -> close cleanly
                        let _ = close_active_scan_tab(&win, &conds);
                        hwnd_to_job.remove(&hwnd);
                        continue;
                    }
                    hwnd_to_job.insert(hwnd, jid);
                }

                let btn_names = read_window_button_names(&win, &conds);
                let Some(job) = match_window_to_job(
                    hwnd,
                    &url,
                    &win_title,
                    &btn_names,
                    &active_jobs,
                    &hwnd_to_job,
                ) else {
                    continue;
                };
                hwnd_to_job.insert(hwnd, job.job_id.clone());

                // Pre-timeout safety close: close stuck scan tab BEFORE watchdog removes the job
                if now_secs.saturating_sub(job.started_at) >= UIA_CLOSE_BEFORE_TIMEOUT_SECS {
                    let _ = close_active_scan_tab(&win, &conds);
                    hwnd_to_job.remove(&hwnd);
                    login_seen_at.remove(&job.job_id);
                    appeal_clicked_at.remove(&job.job_id);
                    form_missing_at.remove(&job.job_id);
                    scanner.resolve_job(
                        Some(&job.job_id),
                        None,
                        None,
                        "need_manual",
                        false,
                        "uia_timeout",
                    );
                    continue;
                }

                // Fast exit if redirected and stuck on Google Sign-In prompt
                let is_signin = url.contains("accounts.google.com/v3/signin")
                    || url.contains("accounts.google.com/ServiceLogin")
                    || url.contains("accounts.google.com/signin/v2");
                if is_signin {
                    let first = login_seen_at
                        .entry(job.job_id.clone())
                        .or_insert_with(Instant::now);
                    if first.elapsed() >= Duration::from_millis(2200) {
                        let _ = close_active_scan_tab(&win, &conds);
                        hwnd_to_job.remove(&hwnd);
                        login_seen_at.remove(&job.job_id);
                        scanner.resolve_job(
                            Some(&job.job_id),
                            None,
                            None,
                            "need_manual",
                            false,
                            "uia_signin",
                        );
                    }
                    continue;
                }

                if !url.contains("antigravity.google.com")
                    && !win_title.to_lowercase().contains("antigravity")
                {
                    continue;
                }
                login_seen_at.remove(&job.job_id);

                let Some(doc) = doc_opt else {
                    continue;
                };
                let page_text = read_document_text(&doc, &conds);
                let cls = classify_appeal_text(&page_text);

                match cls {
                    PageClass::SignInPrompt => {
                        // "Welcome to Antigravity" + "Sign in" -> not signed in -> auto-close immediately
                        let _ = close_active_scan_tab(&win, &conds);
                        hwnd_to_job.remove(&hwnd);
                        scanner.resolve_job(
                            Some(&job.job_id),
                            None,
                            None,
                            "need_manual",
                            false,
                            "uia_not_signed_in",
                        );
                    }
                    PageClass::Active => {
                        let appealed = appeal_clicked_at.remove(&job.job_id).is_some();
                        let _ = close_active_scan_tab(&win, &conds);
                        hwnd_to_job.remove(&hwnd);
                        scanner.resolve_job(
                            Some(&job.job_id),
                            None,
                            None,
                            "active",
                            appealed,
                            "uia",
                        );
                    }
                    PageClass::SuspendedAppealed => {
                        appeal_clicked_at.remove(&job.job_id);
                        let _ = close_active_scan_tab(&win, &conds);
                        hwnd_to_job.remove(&hwnd);
                        scanner.resolve_job(
                            Some(&job.job_id),
                            None,
                            None,
                            "suspended",
                            true,
                            "uia",
                        );
                    }
                    PageClass::SuspendedForm => {
                        if !job.auto_appeal {
                            let _ = close_active_scan_tab(&win, &conds);
                            hwnd_to_job.remove(&hwnd);
                            scanner.resolve_job(
                                Some(&job.job_id),
                                None,
                                None,
                                "suspended",
                                false,
                                "uia",
                            );
                        } else if let Some(clicked_at) = appeal_clicked_at.get(&job.job_id).copied()
                        {
                            let btn_still_there =
                                find_submit_appeal_button(&doc, &conds).is_some();
                            if !btn_still_there || clicked_at.elapsed() >= Duration::from_secs(4) {
                                appeal_clicked_at.remove(&job.job_id);
                                let _ = close_active_scan_tab(&win, &conds);
                                hwnd_to_job.remove(&hwnd);
                                scanner.resolve_job(
                                    Some(&job.job_id),
                                    None,
                                    None,
                                    "suspended",
                                    true,
                                    "uia",
                                );
                            }
                        } else if try_toggle_agree_and_submit(&doc, &conds) {
                            appeal_clicked_at.insert(job.job_id.clone(), Instant::now());
                        } else {
                            let miss = form_missing_at
                                .entry(job.job_id.clone())
                                .or_insert_with(Instant::now);
                            if miss.elapsed() >= Duration::from_secs(3) {
                                form_missing_at.remove(&job.job_id);
                                let _ = close_active_scan_tab(&win, &conds);
                                hwnd_to_job.remove(&hwnd);
                                scanner.resolve_job(
                                    Some(&job.job_id),
                                    None,
                                    None,
                                    "suspended",
                                    false,
                                    "uia",
                                );
                            }
                        }
                    }
                    PageClass::Unknown => {
                        if let Some(clicked_at) = appeal_clicked_at.get(&job.job_id).copied() {
                            if clicked_at.elapsed() >= Duration::from_millis(1200)
                                && find_submit_appeal_button(&doc, &conds).is_none()
                            {
                                appeal_clicked_at.remove(&job.job_id);
                                let _ = close_active_scan_tab(&win, &conds);
                                hwnd_to_job.remove(&hwnd);
                                scanner.resolve_job(
                                    Some(&job.job_id),
                                    None,
                                    None,
                                    "suspended",
                                    true,
                                    "uia",
                                );
                            }
                        }
                    }
                }
            }

            thread::sleep(Duration::from_millis(220));
        }
    });
}
}

#[cfg(windows)]
pub fn spawn_uia_watcher(scanner: Arc<ScannerState>) {
    win_uia_engine::spawn_uia_watcher(scanner);
}

#[cfg(not(windows))]
pub fn spawn_uia_watcher(_scanner: Arc<ScannerState>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_classify_appeal_text() {
        assert_eq!(
            classify_appeal_text(
                "reactivate your access to antigravity\nyour access to antigravity has not been suspended on this account."
            ),
            PageClass::Active
        );
        assert_eq!(
            classify_appeal_text(
                "your antigravity access is active\nyour access to antigravity is active on this account, and no action is needed."
            ),
            PageClass::Active
        );
        assert_eq!(
            classify_appeal_text(
                "reactivate your access to antigravity\nyour access to antigravity has been temporarily suspended due to violating the terms of service.\nsubmit appeal"
            ),
            PageClass::SuspendedForm
        );
        assert_eq!(
            classify_appeal_text(
                "thank you for submitting your appeal. your appeal is under review."
            ),
            PageClass::SuspendedAppealed
        );
        assert_eq!(
            classify_appeal_text("welcome to antigravity\nsign in"),
            PageClass::SignInPrompt
        );
    }

    #[test]
    fn test_extract_query_param() {
        let u = "https://antigravity.google.com/appeal?authuser=user%40gmail.com&cb_job=cb-42&cb_appeal=1";
        assert_eq!(extract_query_param(u, "cb_job"), Some("cb-42".to_string()));
        assert_eq!(
            extract_query_param(u, "authuser"),
            Some("user@gmail.com".to_string())
        );
    }
}
