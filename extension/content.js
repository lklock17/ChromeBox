(() => {
  if (!window.location.pathname.toLowerCase().includes("appeal")) {
    return;
  }

  const params = new URLSearchParams(window.location.search);
  let jobId = params.get("cb_job") || "";
  const authRaw = params.get("authuser");
  let authuser = authRaw !== null && /^\d+$/.test(authRaw) ? Number(authRaw) : null;
  let autoAppeal = params.get("cb_appeal") !== "0";

  let reported = false;
  let appealInProgress = false;
  let statusBadge = null;

  function showBadge(text, color = "#93c5fd") {
    if (!document.body) return;
    if (!statusBadge) {
      statusBadge = document.createElement("div");
      statusBadge.style.cssText = [
        "position:fixed",
        "right:14px",
        "bottom:14px",
        "z-index:2147483647",
        "padding:7px 12px",
        "border-radius:8px",
        "background:rgba(15,23,42,0.94)",
        "border:1px solid rgba(148,163,184,0.35)",
        "font:600 12px/1.3 'Segoe UI',system-ui,sans-serif",
        "box-shadow:0 8px 24px rgba(0,0,0,0.45)",
        "pointer-events:none",
      ].join(";");
      document.body.appendChild(statusBadge);
    }
    statusBadge.style.color = color;
    statusBadge.textContent = `ChromeBox: ${text}`;
  }

  function walkDom(root, visitor) {
    if (!root) return;
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT);
    let node = walker.currentNode;
    while (node) {
      visitor(node);
      if (node.shadowRoot) {
        walkDom(node.shadowRoot, visitor);
      }
      node = walker.nextNode();
    }
  }

  function getAllVisibleText() {
    const chunks = [];
    if (document.body && document.body.innerText) {
      chunks.push(document.body.innerText);
    }
    walkDom(document.body, (el) => {
      if (el.shadowRoot && el.shadowRoot.textContent) {
        chunks.push(el.shadowRoot.textContent);
      }
    });
    return chunks.join("\n").toLowerCase();
  }

  function extractEmailFromPage() {
    if (authRaw && authRaw.includes("@")) {
      return authRaw.trim();
    }
    const emailRe = /[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}/;
    let found = "";
    walkDom(document.body, (el) => {
      if (found) return;
      const aria = el.getAttribute?.("aria-label") || "";
      const title = el.getAttribute?.("title") || "";
      const combined = `${aria} ${title}`;
      if (combined.includes("@")) {
        const m = combined.match(emailRe);
        if (m) found = m[0];
      }
    });
    return found;
  }

  function isElementDisabled(el) {
    if (!el) return true;
    if (el.disabled === true) return true;
    if (el.getAttribute?.("disabled") !== null) return true;
    if (el.getAttribute?.("aria-disabled") === "true") return true;
    return false;
  }

  function findAgreeCheckbox() {
    const candidates = [];
    walkDom(document.body, (el) => {
      const tag = (el.tagName || "").toLowerCase();
      const type = (el.getAttribute?.("type") || "").toLowerCase();
      const role = (el.getAttribute?.("role") || "").toLowerCase();
      if (
        (tag === "input" && type === "checkbox") ||
        role === "checkbox" ||
        tag.includes("checkbox")
      ) {
        candidates.push(el);
      }
    });

    if (candidates.length === 0) return null;
    for (const c of candidates) {
      const parentText = (c.closest?.("label, div, form, section")?.textContent || "").toLowerCase();
      if (parentText.includes("agree") || parentText.includes("terms of service")) {
        return c;
      }
    }
    return candidates[0];
  }

  function findSubmitAppealButton() {
    let found = null;
    walkDom(document.body, (el) => {
      if (found) return;
      const tag = (el.tagName || "").toLowerCase();
      const role = (el.getAttribute?.("role") || "").toLowerCase();
      const isBtn =
        tag === "button" ||
        role === "button" ||
        (tag === "input" && (el.type === "submit" || el.type === "button")) ||
        tag.endsWith("-button");
      if (!isBtn) return;
      const txt = (el.innerText || el.textContent || el.value || "").trim().toLowerCase();
      if (txt.includes("submit appeal")) {
        found = el;
      }
    });
    return found;
  }

  function isCheckboxChecked(el) {
    if (!el) return false;
    if (el.checked === true) return true;
    if (el.getAttribute?.("aria-checked") === "true") return true;
    const innerInput = el.querySelector?.("input[type='checkbox']") || el.shadowRoot?.querySelector?.("input[type='checkbox']");
    return Boolean(innerInput && innerInput.checked);
  }

  function realClick(el) {
    if (!el) return;
    try {
      el.focus?.();
      const opts = { bubbles: true, cancelable: true, composed: true, view: window };
      el.dispatchEvent(new PointerEvent("pointerdown", opts));
      el.dispatchEvent(new MouseEvent("mousedown", opts));
      el.dispatchEvent(new PointerEvent("pointerup", opts));
      el.dispatchEvent(new MouseEvent("mouseup", opts));
      el.click();
    } catch {
      try {
        el.click();
      } catch {
        // Ignore
      }
    }
  }

  function checkAgreeCheckbox(checkbox) {
    if (!checkbox || isCheckboxChecked(checkbox)) return true;

    realClick(checkbox);
    if (isCheckboxChecked(checkbox)) return true;

    // Fallback for React/Angular/Lit controlled native checkbox
    const input =
      checkbox.tagName?.toLowerCase() === "input"
        ? checkbox
        : checkbox.querySelector?.("input[type='checkbox']") ||
          checkbox.shadowRoot?.querySelector?.("input[type='checkbox']");

    if (input && !input.checked) {
      const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "checked")?.set;
      if (setter) {
        setter.call(input, true);
      } else {
        input.checked = true;
      }
      input.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
      input.dispatchEvent(new Event("change", { bubbles: true, composed: true }));
    }

    if (!isCheckboxChecked(checkbox)) {
      const label = checkbox.closest?.("label");
      if (label) realClick(label);
    }

    return isCheckboxChecked(checkbox);
  }

  function classifyPage(text) {
    if (!text || text.length < 18) return null;

    // 1. Active / NOT suspended (MUST check before "suspended")
    if (
      text.includes("has not been suspended on this account") ||
      text.includes("has not been suspended") ||
      text.includes("not been suspended") ||
      text.includes("your antigravity access is active") ||
      text.includes("access to antigravity is active") ||
      text.includes("antigravity access is active") ||
      text.includes("is active on this account") ||
      (text.includes("antigravity") && text.includes("no action is needed")) ||
      text.includes("access has been restored") ||
      text.includes("access to antigravity has been reactivated") ||
      text.includes("has been reactivated")
    ) {
      return { kind: "active" };
    }

    // 2. Appeal already submitted / under review
    if (
      text.includes("appeal has been submitted") ||
      text.includes("appeal submitted") ||
      text.includes("already submitted an appeal") ||
      text.includes("your appeal is under review") ||
      text.includes("we have received your appeal") ||
      text.includes("thank you for submitting")
    ) {
      return { kind: "suspended_appealed" };
    }

    // 3. Suspended (with or without submit appeal form)
    if (
      text.includes("has been temporarily suspended") ||
      text.includes("temporarily suspended due to violating") ||
      text.includes("access to antigravity has been suspended") ||
      (text.includes("submit appeal") && text.includes("suspended"))
    ) {
      return { kind: "suspended_form" };
    }

    return null;
  }

  function sendReport(status, appealed = false) {
    if (reported) return;
    reported = true;

    if (status === "active") {
      showBadge("AG Aktif (Menutup tab...)", "#4ade80");
    } else if (status === "suspended") {
      showBadge(
        appealed ? "AG Suspend -> Appeal Terkirim (Menutup...)" : "AG Suspend (Menutup...)",
        "#ff5c6a"
      );
    } else {
      showBadge("Perlu cek manual", "#fbbf24");
    }

    const email = extractEmailFromPage();
    chrome.runtime.sendMessage({
      type: "CHROMEBOX_AG_REPORT",
      payload: {
        jobId: jobId || null,
        status,
        email: email || null,
        authuser,
        appealed: Boolean(appealed),
      },
    });
  }

  function sleep(ms) {
    return new Promise((r) => setTimeout(r, ms));
  }

  async function runAutoAppealAndReport() {
    if (appealInProgress || reported) return;
    appealInProgress = true;
    showBadge("Suspend terdeteksi -> Centang & Submit Appeal...", "#fbbf24");

    // Step 1: Check the agreement checkbox
    let checkbox = null;
    for (let attempt = 0; attempt < 12; attempt++) {
      checkbox = findAgreeCheckbox();
      if (checkbox) {
        checkAgreeCheckbox(checkbox);
        if (isCheckboxChecked(checkbox)) break;
      }
      await sleep(120);
    }

    // Step 2: Wait for Submit Appeal button to be enabled, then click it
    let clickedSubmit = false;
    for (let attempt = 0; attempt < 20; attempt++) {
      const btn = findSubmitAppealButton();
      if (btn && !isElementDisabled(btn)) {
        realClick(btn);
        clickedSubmit = true;
        showBadge("Klik Submit Appeal, menunggu konfirmasi...", "#fbbf24");
        break;
      }
      if (checkbox && !isCheckboxChecked(checkbox)) {
        checkAgreeCheckbox(checkbox);
      }
      await sleep(120);
    }

    if (!clickedSubmit) {
      sendReport("suspended", false);
      return;
    }

    // Step 3: Wait briefly for appeal submission confirmation or instant reactivation
    const deadline = Date.now() + 5500;
    while (Date.now() < deadline) {
      await sleep(200);
      const text = getAllVisibleText();
      const after = classifyPage(text);
      if (after && after.kind === "active") {
        sendReport("active", true);
        return;
      }
      if (after && after.kind === "suspended_appealed") {
        sendReport("suspended", true);
        return;
      }
      const btnNow = findSubmitAppealButton();
      if (!btnNow) {
        await sleep(350);
        const finalCheck = classifyPage(getAllVisibleText());
        if (finalCheck && finalCheck.kind === "active") {
          sendReport("active", true);
        } else {
          sendReport("suspended", true);
        }
        return;
      }
    }

    // Fallback after clicking submit
    sendReport("suspended", true);
  }

  function evaluateNow() {
    if (reported || appealInProgress) return true;
    const cls = classifyPage(getAllVisibleText());
    if (!cls) return false;

    if (cls.kind === "active") {
      sendReport("active", false);
      return true;
    }

    if (cls.kind === "suspended_appealed") {
      sendReport("suspended", true);
      return true;
    }

    if (cls.kind === "suspended_form") {
      const hasForm = Boolean(findAgreeCheckbox() && findSubmitAppealButton());
      if (autoAppeal && hasForm) {
        runAutoAppealAndReport();
      } else {
        sendReport("suspended", false);
      }
      return true;
    }

    return false;
  }

  function startObserver() {
    showBadge("Mendeteksi status Antigravity...", "#93c5fd");
    if (evaluateNow()) return;

    const observer = new MutationObserver(() => {
      if (evaluateNow()) {
        observer.disconnect();
      }
    });
    if (document.body) {
      observer.observe(document.body, { childList: true, subtree: true, characterData: true });
    }

    const started = Date.now();
    const timer = setInterval(() => {
      if (reported || appealInProgress || evaluateNow()) {
        clearInterval(timer);
        observer.disconnect();
        return;
      }
      if (Date.now() - started >= 11000) {
        clearInterval(timer);
        observer.disconnect();
        if (jobId) {
          sendReport("need_manual", false);
        }
      }
    }, 180);
  }

  // Hydrate tab metadata from background service worker (survives Google SSO redirects that strip cb_job)
  chrome.runtime.sendMessage({ type: "CHROMEBOX_GET_TAB_META" }, (resp) => {
    const meta = resp && resp.meta ? resp.meta : null;
    if (meta) {
      if (!jobId && meta.jobId) jobId = meta.jobId;
      if (authuser === null && meta.authuser !== null && meta.authuser !== undefined) {
        authuser = meta.authuser;
      }
      if (typeof meta.autoAppeal === "boolean") {
        autoAppeal = meta.autoAppeal;
      }
    }
    startObserver();
  });
})();
