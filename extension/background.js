const PORTS = [47823, 47824, 47825, 47826, 47827, 47828];
const loginTimers = new Map();

function tabKey(tabId) {
  return `cb_tab_${tabId}`;
}

async function saveTabMeta(tabId, meta) {
  try {
    await chrome.storage.session.set({ [tabKey(tabId)]: meta });
  } catch {
    // Fallback ignored
  }
}

async function getTabMeta(tabId) {
  try {
    const res = await chrome.storage.session.get(tabKey(tabId));
    return res[tabKey(tabId)] || null;
  } catch {
    return null;
  }
}

async function removeTabMeta(tabId) {
  try {
    await chrome.storage.session.remove(tabKey(tabId));
  } catch {
    // Ignore
  }
}

function parseJobFromUrl(urlStr) {
  if (!urlStr) return null;
  try {
    const u = new URL(urlStr);
    const jobId = u.searchParams.get("cb_job");
    if (!jobId) return null;
    const authRaw = u.searchParams.get("authuser");
    const authuser = authRaw !== null && /^\d+$/.test(authRaw) ? Number(authRaw) : null;
    const email = authRaw && authRaw.includes("@") ? authRaw.trim() : "";
    const autoAppeal = u.searchParams.get("cb_appeal") !== "0";
    return { jobId, authuser, email, autoAppeal, createdAt: Date.now() };
  } catch {
    return null;
  }
}

async function postToChromeBox(payload) {
  for (const port of PORTS) {
    try {
      const resp = await fetch(`http://127.0.0.1:${port}/api/ag-result`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      });
      if (resp.ok) {
        return await resp.json();
      }
    } catch {
      // Try next port
    }
  }
  return null;
}

function clearLoginTimer(tabId) {
  const t = loginTimers.get(tabId);
  if (t) {
    clearTimeout(t);
    loginTimers.delete(tabId);
  }
}

async function trackUrlForTab(tabId, urlStr) {
  if (typeof tabId !== "number" || !urlStr) return;
  const parsed = parseJobFromUrl(urlStr);
  if (parsed) {
    await saveTabMeta(tabId, parsed);
    clearLoginTimer(tabId);
    return;
  }

  // If a tracked scan tab lands and stays on Google Sign-In prompt, report fast instead of waiting for timeout
  const isLoginPrompt =
    urlStr.includes("accounts.google.com/v3/signin") ||
    urlStr.includes("accounts.google.com/ServiceLogin") ||
    urlStr.includes("accounts.google.com/signin/v2");

  if (isLoginPrompt) {
    const meta = await getTabMeta(tabId);
    if (meta && meta.jobId && !loginTimers.has(tabId)) {
      const timer = setTimeout(async () => {
        loginTimers.delete(tabId);
        try {
          const currentTab = await chrome.tabs.get(tabId);
          const curUrl = currentTab?.url || "";
          if (
            curUrl.includes("accounts.google.com/v3/signin") ||
            curUrl.includes("accounts.google.com/ServiceLogin") ||
            curUrl.includes("accounts.google.com/signin/v2")
          ) {
            const result = await postToChromeBox({
              jobId: meta.jobId,
              status: "need_manual",
              email: meta.email || null,
              authuser: meta.authuser,
              appealed: false,
            });
            await removeTabMeta(tabId);
            if (result && result.shouldClose === true) {
              chrome.tabs.remove(tabId).catch(() => {});
            }
          }
        } catch {
          // Tab already closed
        }
      }, 2800);
      loginTimers.set(tabId, timer);
    }
  } else if (urlStr.includes("antigravity.google.com")) {
    clearLoginTimer(tabId);
  }
}

chrome.tabs.onCreated.addListener((tab) => {
  const url = tab.pendingUrl || tab.url || "";
  if (tab.id !== undefined && url) {
    trackUrlForTab(tab.id, url);
  }
});

chrome.tabs.onUpdated.addListener((tabId, changeInfo, tab) => {
  const url = changeInfo.url || tab.pendingUrl || tab.url || "";
  if (url) {
    trackUrlForTab(tabId, url);
  }
});

chrome.tabs.onRemoved.addListener((tabId) => {
  clearLoginTimer(tabId);
  removeTabMeta(tabId);
});

chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
  if (!message) return;

  if (message.type === "CHROMEBOX_GET_TAB_META") {
    const tabId = sender.tab?.id;
    (async () => {
      const meta = typeof tabId === "number" ? await getTabMeta(tabId) : null;
      sendResponse({ meta });
    })();
    return true;
  }

  if (message.type === "CHROMEBOX_AG_REPORT") {
    const tabId = sender.tab?.id;
    (async () => {
      const saved = typeof tabId === "number" ? await getTabMeta(tabId) : null;
      const payload = {
        jobId: message.payload.jobId || (saved ? saved.jobId : null),
        status: message.payload.status,
        email: message.payload.email || (saved ? saved.email : null) || null,
        authuser:
          message.payload.authuser !== null && message.payload.authuser !== undefined
            ? message.payload.authuser
            : saved
            ? saved.authuser
            : null,
        appealed: Boolean(message.payload.appealed),
      };

      const result = await postToChromeBox(payload);
      if (typeof tabId === "number") {
        clearLoginTimer(tabId);
        await removeTabMeta(tabId);
      }

      if (result && result.shouldClose === true && typeof tabId === "number") {
        setTimeout(() => {
          chrome.tabs.remove(tabId).catch(() => {});
        }, 80);
      }
      sendResponse({ ok: Boolean(result), result });
    })();
    return true;
  }
});
