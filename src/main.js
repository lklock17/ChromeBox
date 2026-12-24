import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ICONS } from "./icons.js";

const state = {
  profiles: [],
  customProfiles: [],
  groups: [],
  agStatuses: {},
  accountPlans: {},
  accountCredentials: {},
  totpEntries: [],
  totpCodes: {},
  totpLastPeriod: -1,
  totpQuickInput: "",
  totpQuickPreview: null,
  totpQuickError: "",
  totpModalActive: null,
  forwarders: {},
  mailApiConfig: {
    baseUrl: "https://mail.devcurl.me",
    apiKey: "",
    defaultTargetEmail: "",
  },
  otpcepatConfig: {
    autoEnabled: false,
    apiKey: "",
    serviceTier: "promo",
    countryId: "",
    countryName: "",
    serviceId: "",
    serviceName: "",
    operatorId: "random",
  },
  otpCache: {
    profile: null,
    countries: [],
    specialServices: [],
    servicesByCountry: {},
    operatorsByCountry: {},
  },
  captchaConfig: {
    autoSolve: true,
    deepgramApiKey: "",
  },
  otpActiveOrders: [],
  forwarderJobs: [],
  scanner: {
    running: false,
    serverPort: 47823,
    concurrency: 3,
    autoAppeal: true,
    total: 0,
    completed: 0,
    activeJobs: [],
    queuedCount: 0,
    activeFound: 0,
    suspendedFound: 0,
    appealedFound: 0,
    manualFound: 0,
  },
  autoLoginJobs: [],
  bulkCreate: {
    running: false,
    paused: false,
    total: 0,
    completed: 0,
    currentIndex: 0,
    currentEmail: "",
    currentDirectory: "",
    currentJobId: "",
    currentStep: "",
    successCount: 0,
    qrCount: 0,
    failedCount: 0,
    skippedCount: 0,
    duplicateCount: 0,
    invalidCount: 0,
    startedAt: 0,
    updatedAt: 0,
    results: [],
  },
  proxyConfig: {
    source: "list",
    defaultEnabled: false,
    pool: [],
    nextIndex: 0,
    flashproxyApiKey: "",
    flashproxyPlanId: "",
    flashproxyCountry: "",
    flashproxyProtocol: "http",
    flashproxySession: "rotating",
    flashproxyStickyMinutes: 30,
  },
  activeRelays: 0,
  fpCache: {
    overview: null,
    locationsByPlan: {},
  },
  appVersion: "",
  updateInfo: null,
  updateDismissed: false,
  updateChecking: false,
  updateInstalling: false,
  extensionDir: "",
  settings: {
    chromeExeOverride: "",
    userDataDirOverride: "",
    minimizeOnLaunch: false,
    viewMode: "grid",
    sortBy: "recent",
    splitMultiAccounts: false,
    scanThreads: 3,
    autoSubmitAppeal: true,
    autoCheckUpdates: true,
    sidebarCollapsed: false,
  },
  chromeExe: "",
  userDataDir: "",
  chromeError: null,
  avatars: new Map(),
  openStandard: new Set(),
  openCustom: new Set(),
  expandedAccounts: new Set(),
  selectedProfiles: new Set(),
  activeFilter: "all",
  search: "",
  logs: [],
  logDrawerOpen: false,
  logUnread: 0,
  logCategory: "all",
};

const el = {
  appShell: document.getElementById("app"),
  btnToggleSidebar: document.getElementById("btnToggleSidebar"),
  titlebarLogo: document.getElementById("titlebarLogo"),
  titlebarVersion: document.getElementById("titlebarVersion"),
  btnWinMin: document.getElementById("btnWinMin"),
  btnWinMax: document.getElementById("btnWinMax"),
  btnWinClose: document.getElementById("btnWinClose"),
  brandLogo: document.getElementById("brandLogo"),
  totalSubtitle: document.getElementById("totalSubtitle"),
  countAll: document.getElementById("countAll"),
  countPinned: document.getElementById("countPinned"),
  countRecent: document.getElementById("countRecent"),
  countCustom: document.getElementById("countCustom"),
  countWithProxy: document.getElementById("countWithProxy"),
  countAuth2fa: document.getElementById("countAuth2fa"),
  countOtpOrders: document.getElementById("countOtpOrders"),
  countAgActive: document.getElementById("countAgActive"),
  countAgSuspended: document.getElementById("countAgSuspended"),
  countAgUnchecked: document.getElementById("countAgUnchecked"),
  countLoggedIn: document.getElementById("countLoggedIn"),
  countPaused: document.getElementById("countPaused"),
  countLoggedOut: document.getElementById("countLoggedOut"),
  countPaidPlan: document.getElementById("countPaidPlan"),
  countMultiAccount: document.getElementById("countMultiAccount"),
  groupList: document.getElementById("groupList"),
  btnAddGroup: document.getElementById("btnAddGroup"),
  chromeStatus: document.getElementById("chromeStatus"),
  btnNewProfile: document.getElementById("btnNewProfile"),
  btnSettings: document.getElementById("btnSettings"),
  searchInput: document.getElementById("searchInput"),
  btnClearSearch: document.getElementById("btnClearSearch"),
  btnSplitMode: document.getElementById("btnSplitMode"),
  btnOpenAuth2fa: document.getElementById("btnOpenAuth2fa"),
  btnScanAg: document.getElementById("btnScanAg"),
  sortSelect: document.getElementById("sortSelect"),
  btnViewGrid: document.getElementById("btnViewGrid"),
  btnViewList: document.getElementById("btnViewList"),
  btnRefresh: document.getElementById("btnRefresh"),
  appVersionLabel: document.getElementById("appVersionLabel"),
  btnCheckUpdate: document.getElementById("btnCheckUpdate"),
  updateBar: document.getElementById("updateBar"),
  scanBar: document.getElementById("scanBar"),
  loginBar: document.getElementById("loginBar"),
  forwarderBar: document.getElementById("forwarderBar"),
  bulkCreateBar: document.getElementById("bulkCreateBar"),
  contextBanner: document.getElementById("contextBanner"),
  errorBanner: document.getElementById("errorBanner"),
  selectionBar: document.getElementById("selectionBar"),
  profileContainer: document.getElementById("profileContainer"),
  auth2faView: document.getElementById("auth2faView"),
  otpCepatView: document.getElementById("otpCepatView"),
  emptyState: document.getElementById("emptyState"),
  modalBackdrop: document.getElementById("modalBackdrop"),
  modalDialog: document.getElementById("modalDialog"),
  logDrawer: document.getElementById("logDrawer"),
  logBubbleBtn: document.getElementById("logBubbleBtn"),
  logBubbleDot: document.getElementById("logBubbleDot"),
  logBubbleBadge: document.getElementById("logBubbleBadge"),
  logCountBadge: document.getElementById("logCountBadge"),
  logList: document.getElementById("logList"),
  logFilterRow: document.getElementById("logFilterRow"),
  btnCopyLogs: document.getElementById("btnCopyLogs"),
  btnClearLogs: document.getElementById("btnClearLogs"),
  btnCloseLogs: document.getElementById("btnCloseLogs"),
  toastContainer: document.getElementById("toastContainer"),
};

function esc(value) {
  return String(value ?? "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

function initialsOf(name) {
  const clean = (name || "?").trim();
  const parts = clean.split(/\s+/).filter(Boolean);
  if (parts.length >= 2) {
    return (parts[0][0] + parts[1][0]).toUpperCase();
  }
  return clean.slice(0, 2).toUpperCase();
}

function agKey(directory, email) {
  const d = (directory || "").trim();
  const em = (email || "").trim().toLowerCase();
  return em ? `${d}::${em}` : `${d}::__profile__`;
}

function getAccountAgRecord(directory, email) {
  const rec = state.agStatuses[agKey(directory, email)];
  if (rec && rec.status) return rec;
  if (email) {
    const fallback = state.agStatuses[agKey(directory, "")];
    if (fallback && fallback.status) return fallback;
  }
  return null;
}

function getAccountAgStatus(directory, email) {
  const rec = getAccountAgRecord(directory, email);
  return rec ? rec.status : "";
}

function getSavedCredentialPipe(directory, email) {
  const exact = state.accountCredentials[agKey(directory, email)];
  if (exact) return exact;
  const prof = state.accountCredentials[agKey(directory, "")];
  if (prof) return prof;
  const em = String(email || "").trim().toLowerCase();
  if (em) {
    const prefix = `${em}|`;
    for (const val of Object.values(state.accountCredentials || {})) {
      if (typeof val === "string" && val.toLowerCase().startsWith(prefix)) {
        return val;
      }
    }
  }
  return "";
}

function getAccountForwarder(directory, email) {
  const exact = state.forwarders[agKey(directory, email)];
  if (exact && exact.targetEmail) return exact;
  if (email) {
    const prof = state.forwarders[agKey(directory, "")];
    if (prof && prof.targetEmail) return prof;
  }
  return null;
}

function isAccountAppealed(directory, email) {
  const rec = getAccountAgRecord(directory, email);
  return Boolean(rec && rec.appealed);
}

function isProfileAppealed(profile) {
  const accounts = profile.accounts || [];
  if (accounts.length === 0) {
    return isAccountAppealed(profile.directory, profile.email || "");
  }
  return accounts.some((a) => isAccountAppealed(profile.directory, a.email));
}

function getProfileAggregateAgStatus(profile) {
  const accounts = profile.accounts || [];
  if (accounts.length === 0) {
    return getAccountAgStatus(profile.directory, profile.email || "");
  }
  const statuses = accounts
    .map((a) => getAccountAgStatus(profile.directory, a.email))
    .filter(Boolean);
  if (statuses.length === 0) {
    return getAccountAgStatus(profile.directory, "");
  }
  if (statuses.includes("active")) return "active";
  if (statuses.includes("suspended")) return "suspended";
  if (statuses.includes("need_manual")) return "need_manual";
  return "";
}

function agLabel(status) {
  if (status === "active") return "AG Aktif";
  if (status === "suspended") return "AG Suspend";
  if (status === "need_manual") return "AG Cek Manual";
  return "";
}

function agNameClass(status) {
  if (status === "active") return "ag-name-active";
  if (status === "suspended") return "ag-name-suspended";
  return "";
}

function agSortRankActiveFirst(status) {
  if (status === "active") return 0;
  if (status === "need_manual") return 1;
  if (status === "") return 2;
  return 3;
}

function agSortRankSuspendedFirst(status) {
  if (status === "suspended") return 0;
  if (status === "need_manual") return 1;
  if (status === "active") return 2;
  return 3;
}

function effectivePlanOf(profile) {
  const manual = (profile.planOverride || "").trim();
  if (manual) return manual;
  return (profile.detectedPlan || "").trim();
}

function getAccountPlanOverride(directory, email) {
  const cleanEmail = String(email || "").trim();
  if (!cleanEmail) return "";
  return String(state.accountPlans[agKey(directory, cleanEmail)] || "").trim();
}

function effectiveSplitAccountPlan(profile, acc, idx) {
  const accOverride = getAccountPlanOverride(profile.directory, acc?.email);
  if (accOverride) return accOverride;
  if (idx === 0) return effectivePlanOf(profile);
  if (String(acc?.hostedDomain || "").trim()) return "Workspace";
  if (acc?.status === "logged_in" || acc?.status === "paused") return "Free";
  return "";
}

function isPaidPlan(plan) {
  const p = (plan || "").trim().toLowerCase();
  return p !== "" && p !== "free";
}

function planStyleClass(plan) {
  const p = (plan || "").trim().toLowerCase();
  if (p.includes("ultra")) return "plan-ultra";
  if (p.includes("pro")) return "plan-pro";
  if (p.includes("plus")) return "plan-plus";
  if (p.includes("workspace")) return "plan-workspace";
  if (p === "free") return "plan-free";
  return "plan-other";
}

function planSortRank(plan) {
  const p = (plan || "").trim().toLowerCase();
  if (p.includes("ultra")) return 0;
  if (p.includes("pro")) return 1;
  if (p.includes("plus")) return 2;
  if (p.includes("workspace")) return 3;
  if (p && p !== "free") return 4;
  if (p === "free") return 5;
  return 6;
}

function authLabel(status) {
  if (status === "logged_in") return "Login";
  if (status === "paused") return "Paused";
  return "Logout";
}

function authTooltip(item) {
  if (item.authStatus === "logged_in") {
    return "Akun Google aktif login di profil ini";
  }
  if (item.authStatus === "paused") {
    return "Sesi akun Google kadaluarsa / Paused — perlu login ulang di Chrome";
  }
  return "Tidak ada akun Google yang login (Logout)";
}

function authSortRank(status) {
  if (status === "logged_in") return 0;
  if (status === "paused") return 1;
  return 2;
}

let localLogSeq = 1;

function formatLogTime(tsMs) {
  const d = new Date(tsMs || Date.now());
  const hh = String(d.getHours()).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  const ss = String(d.getSeconds()).padStart(2, "0");
  return `${hh}:${mm}:${ss}`;
}

function appendLogEntry(entry) {
  if (!entry || !entry.message) return;
  state.logs.push(entry);
  if (state.logs.length > 300) {
    state.logs.splice(0, state.logs.length - 300);
  }
  if (!state.logDrawerOpen) {
    state.logUnread += 1;
  }
  renderLogWidget();
}

function pushLocalLog(level, category, message) {
  appendLogEntry({
    id: `ui-${localLogSeq++}`,
    ts: Date.now(),
    level,
    category,
    message: String(message || ""),
  });
}

function renderLogWidget() {
  if (!el.logBubbleBtn) return;

  const hasActiveJob =
    Boolean(state.scanner?.running) ||
    (state.autoLoginJobs || []).some((j) =>
      ["launching", "running", "waiting_manual"].includes(j.status)
    ) ||
    (state.forwarderJobs || []).some((j) =>
      ["launching", "running", "waiting_otp", "waiting_manual"].includes(j.status)
    );
  const lastLog = state.logs[state.logs.length - 1];
  const hasError = lastLog?.level === "error" && state.logUnread > 0;

  if (el.logBubbleDot) {
    el.logBubbleDot.classList.toggle("is-active", hasActiveJob);
    el.logBubbleDot.classList.toggle("is-error", hasError);
  }
  if (el.logBubbleBadge) {
    if (state.logUnread > 0 && !state.logDrawerOpen) {
      el.logBubbleBadge.textContent = state.logUnread > 99 ? "99+" : String(state.logUnread);
      el.logBubbleBadge.classList.remove("hidden");
    } else {
      el.logBubbleBadge.classList.add("hidden");
    }
  }
  if (el.logCountBadge) {
    el.logCountBadge.textContent = String(state.logs.length);
  }
  if (el.logDrawer) {
    el.logDrawer.classList.toggle("hidden", !state.logDrawerOpen);
  }
  if (!state.logDrawerOpen || !el.logList) return;

  const filtered =
    state.logCategory === "all"
      ? state.logs
      : state.logs.filter((x) => x.category === state.logCategory);

  if (filtered.length === 0) {
    el.logList.innerHTML = `<div class="log-empty">Belum ada log untuk kategori ini.</div>`;
    return;
  }

  el.logList.innerHTML = filtered
    .map(
      (entry) => `
      <div class="log-row lvl-${esc(entry.level || "info")}">
        <span class="log-ts">${formatLogTime(entry.ts)}</span>
        <span class="log-cat">${esc((entry.category || "sys").toUpperCase())}</span>
        <span class="log-msg">${esc(entry.message)}</span>
      </div>
    `
    )
    .join("");
  el.logList.scrollTop = el.logList.scrollHeight;
}

function showToast(message, type = "info") {
  const node = document.createElement("div");
  node.className = `toast ${type}`;
  node.textContent = message;
  el.toastContainer.appendChild(node);
  setTimeout(() => {
    node.remove();
  }, 2600);
  if (type === "error" || type === "success") {
    pushLocalLog(type === "error" ? "error" : "success", "ui", message);
  }
}

function hydrateStaticIcons() {
  if (el.titlebarLogo) el.titlebarLogo.innerHTML = ICONS.logo;
  if (el.btnToggleSidebar) el.btnToggleSidebar.innerHTML = ICONS.panelLeft;
  if (el.btnWinMin) el.btnWinMin.innerHTML = ICONS.winMin;
  if (el.btnWinMax) el.btnWinMax.innerHTML = ICONS.winMax;
  if (el.btnWinClose) el.btnWinClose.innerHTML = ICONS.winClose;

  el.brandLogo.innerHTML = ICONS.logo;
  el.btnAddGroup.innerHTML = ICONS.plus;
  el.btnSettings.innerHTML = ICONS.settings;
  el.btnClearSearch.innerHTML = ICONS.close;
  el.btnViewGrid.innerHTML = ICONS.grid;
  el.btnViewList.innerHTML = ICONS.list;
  el.btnRefresh.innerHTML = ICONS.refresh;
  if (el.btnCloseLogs) el.btnCloseLogs.innerHTML = ICONS.close;

  document.querySelectorAll("[data-icon]").forEach((node) => {
    const key = node.getAttribute("data-icon");
    if (ICONS[key]) {
      node.innerHTML = ICONS[key];
    }
  });
}

let reloadTimer = null;
function scheduleDashboardRefresh() {
  if (reloadTimer) return;
  reloadTimer = setTimeout(() => {
    reloadTimer = null;
    loadDashboard(false);
  }, 250);
}

async function loadDashboard(showNotify = false) {
  try {
    const data = await invoke("get_dashboard_data");
    state.profiles = data.profiles || [];
    state.customProfiles = data.customProfiles || [];
    state.groups = data.groups || [];
    state.agStatuses = data.agStatuses || {};
    state.accountPlans = data.accountPlans || {};
    state.accountCredentials = data.accountCredentials || {};
    state.totpEntries = data.totpEntries || [];
    state.forwarders = data.forwarders || {};
    state.mailApiConfig = {
      baseUrl: "https://mail.devcurl.me",
      apiKey: "",
      defaultTargetEmail: "",
      ...(data.mailApiConfig || {}),
    };
    state.otpcepatConfig = {
      autoEnabled: false,
      apiKey: "",
      serviceTier: "promo",
      countryId: "",
      countryName: "",
      serviceId: "",
      serviceName: "",
      operatorId: "random",
      ...(data.otpcepatConfig || {}),
    };
    state.forwarderJobs = data.forwarderJobs || [];
    state.captchaConfig = {
      autoSolve: true,
      deepgramApiKey: "",
      ...(data.captchaConfig || {}),
    };
    state.scanner = data.scanner || state.scanner;
    state.autoLoginJobs = data.autoLoginJobs || [];
    state.bulkCreate = data.bulkCreate || state.bulkCreate;
    state.proxyConfig = { ...state.proxyConfig, ...(data.proxyConfig || {}) };
    state.activeRelays = data.activeRelays || 0;
    state.appVersion = data.appVersion || state.appVersion || "1.4.23";
    state.extensionDir = data.extensionDir || "";
    state.settings = data.settings || state.settings;
    state.chromeExe = data.chromeExe || "";
    state.userDataDir = data.userDataDir || "";
    state.chromeError = data.chromeError || null;

    if (el.appVersionLabel) {
      el.appVersionLabel.textContent = `ChromeBox v${state.appVersion}`;
    }
    if (el.titlebarVersion) {
      el.titlebarVersion.textContent = `v${state.appVersion}`;
    }

    el.sortSelect.value = state.settings.sortBy || "recent";
    syncSidebarCollapsed();
    syncViewToggleButtons();
    syncSplitModeButton();
    renderChromeStatus();
    renderUpdateBar();
    renderScanBar();
    renderLoginBar();
    renderForwarderBar();
    renderBulkCreateBar();
    renderSidebarCountsAndGroups();
    renderProfiles();
    if (state.activeFilter === "authenticator") {
      refreshTotpCodes();
    }

    if (showNotify) {
      showToast(`Daftar profil diperbarui (${state.profiles.length} profil Chrome)`, "success");
    }

    loadMissingAvatars();
    refreshOpenProfiles();
  } catch (err) {
    showToast(`Gagal memuat profil: ${err}`, "error");
  }
}

function isItemOpen(item) {
  if (!item) return false;
  return item.kind === "custom"
    ? state.openCustom.has(item.directory)
    : state.openStandard.has(item.directory);
}

function renderOpenBadgeHtml(isOpen) {
  return `<span class="open-pill ${isOpen ? "" : "hidden"}" data-open-badge="1" title="Profil sedang terbuka — klik kartu untuk fokus ke jendela yang sudah ada">Open</span>`;
}

async function refreshOpenProfiles() {
  try {
    const snap = await invoke("get_open_chrome_profiles");
    state.openStandard = new Set(Array.isArray(snap?.standard) ? snap.standard : []);
    state.openCustom = new Set(Array.isArray(snap?.custom) ? snap.custom : []);

    const cards = el.profileContainer.querySelectorAll("[data-launch-kind][data-launch-dir]");
    for (const node of cards) {
      const kind = node.getAttribute("data-launch-kind");
      const dir = node.getAttribute("data-launch-dir") || "";
      const isOpen = kind === "custom" ? state.openCustom.has(dir) : state.openStandard.has(dir);
      node.classList.toggle("is-open", isOpen);
      const badge = node.querySelector('[data-open-badge="1"]');
      if (badge) {
        badge.classList.toggle("hidden", !isOpen);
      }
    }
  } catch {
    // Abaikan jika gagal polling window terbuka
  }
}

async function loadMissingAvatars() {
  const stdMissing = state.profiles
    .filter((p) => p.hasAvatar && p.avatarFile && !state.avatars.has(p.directory))
    .map((p) => ({
      key: p.directory,
      directory: p.directory,
      avatarFile: p.avatarFile,
      userDataDir: "",
    }));

  const customMissing = state.customProfiles
    .filter((cp) => cp.hasAvatar && cp.avatarFile && !state.avatars.has(cp.id))
    .map((cp) => ({
      key: cp.id,
      directory: cp.chromeDirectory || "Default",
      avatarFile: cp.avatarFile,
      userDataDir: cp.userDataDir || "",
    }));

  const missing = [...stdMissing, ...customMissing];
  if (missing.length === 0) return;

  try {
    const map = await invoke("get_profile_avatars", { requests: missing });
    let updated = 0;
    for (const [dir, dataUrl] of Object.entries(map || {})) {
      state.avatars.set(dir, dataUrl);
      updated += 1;
    }
    if (updated > 0) {
      patchVisibleAvatars();
    }
  } catch {
    // Non-fatal
  }
}

function patchVisibleAvatars() {
  document.querySelectorAll("[data-avatar-dir]").forEach((node) => {
    const dir = node.getAttribute("data-avatar-dir");
    const url = state.avatars.get(dir);
    if (url && !node.querySelector("img")) {
      node.innerHTML = `<img src="${url}" alt="" loading="lazy" />`;
    }
  });
}

function syncViewToggleButtons() {
  const isGrid = state.settings.viewMode !== "list";
  el.btnViewGrid.classList.toggle("active", isGrid);
  el.btnViewList.classList.toggle("active", !isGrid);
}

function syncSplitModeButton() {
  const on = Boolean(state.settings.splitMultiAccounts);
  el.btnSplitMode.classList.toggle("active", on);
  el.btnSplitMode.title = on
    ? "Mode Pisah per Akun AKTIF (klik untuk kembali ke mode profil)"
    : "Pisahkan profil multi-akun menjadi kartu terpisah per akun";
}

function maskProxyPreview(raw) {
  const s = String(raw || "").trim();
  if (!s) return "";
  let scheme = "http";
  let rem = s;
  const schemeIdx = rem.indexOf("://");
  if (schemeIdx !== -1) {
    scheme = rem.slice(0, schemeIdx).toLowerCase();
    rem = rem.slice(schemeIdx + 3).replace(/\/+$/, "");
  }

  let hostPort = "";
  let user = "";
  const atIdx = rem.lastIndexOf("@");
  if (atIdx !== -1) {
    const left = rem.slice(0, atIdx);
    const right = rem.slice(atIdx + 1);
    if (/:\d+$/.test(right)) {
      hostPort = right;
      user = left.split(":")[0] || "";
    } else {
      hostPort = left;
      user = right.split(":")[0] || "";
    }
  } else {
    const bracketMatch = rem.match(/^(\[[^\]]+\]:\d+)(?::([^:]+):.*)?$/);
    if (bracketMatch) {
      hostPort = bracketMatch[1];
      user = bracketMatch[2] || "";
    } else {
      const parts = rem.split(":");
      if (parts.length >= 2) {
        hostPort = `${parts[0]}:${parts[1]}`;
        if (parts.length >= 4) {
          user = parts[2] || "";
        }
      } else {
        hostPort = rem;
      }
    }
  }

  let countryTag = "";
  const cMatch = user.match(/[-_]country[-_]([A-Za-z]{2,3})/i);
  if (cMatch) {
    countryTag = ` (${cMatch[1].toUpperCase()})`;
  }
  const protoTag = scheme.startsWith("socks") ? " [SOCKS5]" : "";
  return `${hostPort}${countryTag}${protoTag}`;
}

function getNextPoolProxyPreview() {
  const pool = state.proxyConfig?.pool || [];
  if (pool.length === 0) return "";
  const idx = (state.proxyConfig.nextIndex || 0) % pool.length;
  return pool[idx] || pool[0] || "";
}

function isProxyConfigured() {
  const cfg = state.proxyConfig || {};
  if (cfg.source === "flashproxy_api") {
    return Boolean((cfg.flashproxyApiKey || "").trim() && (cfg.flashproxyPlanId || "").trim());
  }
  return (cfg.pool || []).length > 0;
}

function getProxySourceSummary() {
  const cfg = state.proxyConfig || {};
  if (cfg.source === "flashproxy_api") {
    if (!cfg.flashproxyApiKey || !cfg.flashproxyPlanId) {
      return "FlashProxy API belum diatur di Pengaturan";
    }
    const cc = cfg.flashproxyCountry ? cfg.flashproxyCountry : "Any";
    const proto = (cfg.flashproxyProtocol || "http").toUpperCase();
    return `Auto-generate FlashProxy API (${proto} • ${cc})`;
  }
  const len = (cfg.pool || []).length;
  if (len === 0) return "Daftar Proxy di Pengaturan masih kosong";
  const next = getNextPoolProxyPreview();
  return `Otomatis dari Daftar Proxy (${len} tersedia${next ? ` • berikutnya ${maskProxyPreview(next)}` : ""})`;
}

function renderChromeStatus() {
  const total = state.profiles.length + state.customProfiles.length;
  const loggedIn =
    state.profiles.filter((p) => p.authStatus === "logged_in").length +
    state.customProfiles.filter((cp) => cp.authStatus === "logged_in").length;
  el.totalSubtitle.textContent = `${total} profil | ${loggedIn} login`;

  if (state.chromeError) {
    el.chromeStatus.className = "status-pill err";
    el.chromeStatus.querySelector(".status-text").textContent = "Chrome perlu dikonfigurasi";
    el.errorBanner.textContent = state.chromeError;
    el.errorBanner.classList.remove("hidden");
  } else {
    el.chromeStatus.className = "status-pill ok";
    el.chromeStatus.querySelector(".status-text").textContent = `Chrome siap (Port ${state.scanner.serverPort})`;
    el.errorBanner.classList.add("hidden");
  }
}

function renderScanBar() {
  const s = state.scanner;
  el.btnScanAg.classList.toggle("running", Boolean(s && s.running));

  if (!s || !s.running) {
    el.scanBar.classList.add("hidden");
    el.scanBar.innerHTML = "";
    return;
  }

  const pct = s.total > 0 ? Math.min(100, Math.round((s.completed / s.total) * 100)) : 0;
  const nowSec = Math.floor(Date.now() / 1000);
  const jobsHtml = (s.activeJobs || [])
    .map((job) => {
      const elapsed = Math.max(0, nowSec - (job.startedAt || nowSec));
      const slotTag = job.authuser !== null && job.authuser !== undefined ? ` /u/${job.authuser}` : "";
      return `
        <div class="scan-job-pill">
          <div class="scan-job-info">
            <div class="scan-job-title">${esc(job.profileName || job.directory)}${esc(slotTag)}</div>
            <div class="scan-job-sub">${esc(job.email || job.directory)} | ${elapsed}d</div>
          </div>
          <div class="scan-job-btns">
            <button class="mini-pill-btn green" data-resolve-job="${esc(job.jobId)}" data-resolve-status="active" title="Tandai Aktif (Hijau)">Aktif</button>
            <button class="mini-pill-btn red" data-resolve-job="${esc(job.jobId)}" data-resolve-status="suspended" title="Tandai Suspend (Merah)">Suspend</button>
            <button class="mini-pill-btn gray" data-resolve-job="${esc(job.jobId)}" data-resolve-status="need_manual" title="Lewati ke antrean berikutnya">Lewati</button>
          </div>
        </div>
      `;
    })
    .join("");

  el.scanBar.innerHTML = `
    <div class="scan-bar-head">
      <div class="scan-stats">
        <strong>Scan Antigravity (${s.concurrency} paralel${s.autoAppeal ? " + Auto Appeal" : ""})</strong>
        <span>Progres: <strong>${s.completed} / ${s.total}</strong> (${pct}%) | Antrean: ${s.queuedCount}</span>
        <span class="scan-stat-green">Aktif: ${s.activeFound}</span>
        <span class="scan-stat-red">Suspend: ${s.suspendedFound}</span>
        ${s.appealedFound ? `<span class="scan-stat-amber">Appealed: ${s.appealedFound}</span>` : ""}
        <span class="scan-stat-amber">Manual: ${s.manualFound}</span>
      </div>
      <div style="display:flex;gap:6px;">
        <button class="btn-danger" id="btnStopScan">Hentikan Scan</button>
      </div>
    </div>
    <div class="scan-progress-track">
      <div class="scan-progress-fill" style="width:${pct}%"></div>
    </div>
    ${jobsHtml ? `<div class="scan-jobs-row">${jobsHtml}</div>` : ""}
  `;
  el.scanBar.classList.remove("hidden");
}

function renderLoginBar() {
  const jobs = state.autoLoginJobs || [];
  if (jobs.length === 0) {
    el.loginBar.classList.add("hidden");
    el.loginBar.innerHTML = "";
    return;
  }

  const nowSec = Math.floor(Date.now() / 1000);
  const statusMeta = (status) => {
    if (status === "success") return { cls: "login-status-success", label: "Berhasil" };
    if (status === "waiting_manual") return { cls: "login-status-waiting", label: "Butuh Aksi" };
    if (status === "failed") return { cls: "login-status-failed", label: "Gagal" };
    if (status === "cancelled") return { cls: "login-status-cancelled", label: "Dihentikan" };
    return { cls: "login-status-running", label: "Berjalan" };
  };

  const rowsHtml = jobs
    .map((job) => {
      const active =
        job.status === "launching" || job.status === "running" || job.status === "waiting_manual";
      const elapsed = Math.max(0, nowSec - (job.startedAt || nowSec));
      const sm = statusMeta(job.status);
      const totpTag = job.hasTotp ? " + TOTP" : "";
      const actionBtn = active
        ? `<button class="mini-pill-btn red" data-cancel-login="${esc(job.jobId)}" title="Hentikan auto-login">Stop</button>`
        : `<button class="mini-pill-btn gray" data-dismiss-login="${esc(job.jobId)}" title="Tutup notifikasi">Tutup</button>`;

      return `
        <div class="login-job-pill ${sm.cls}">
          <div class="login-job-main">
            <div class="login-job-head">
              <span class="login-status-badge ${sm.cls}">${sm.label}</span>
              <strong>${esc(job.email)}</strong>
              <span class="login-job-meta">(${esc(job.directory)}${totpTag}) • ${elapsed}d</span>
            </div>
            <div class="login-job-step">${esc(job.step || "")}</div>
          </div>
          <div class="scan-job-btns">${actionBtn}</div>
        </div>
      `;
    })
    .join("");

  el.loginBar.innerHTML = `<div class="login-jobs-list">${rowsHtml}</div>`;
  el.loginBar.classList.remove("hidden");
}

function renderForwarderBar() {
  if (!el.forwarderBar) return;
  const jobs = state.forwarderJobs || [];
  if (jobs.length === 0) {
    el.forwarderBar.classList.add("hidden");
    el.forwarderBar.innerHTML = "";
    return;
  }

  const nowSec = Math.floor(Date.now() / 1000);
  const statusMeta = (status) => {
    if (status === "success") return { cls: "login-status-success", label: "Aktif" };
    if (status === "waiting_otp") return { cls: "login-status-waiting", label: "Cek OTP" };
    if (status === "waiting_manual") return { cls: "login-status-waiting", label: "Butuh Aksi" };
    if (status === "failed") return { cls: "login-status-failed", label: "Gagal" };
    if (status === "cancelled") return { cls: "login-status-cancelled", label: "Dihentikan" };
    return { cls: "login-status-running", label: "Forwarding" };
  };

  const rowsHtml = jobs
    .map((job) => {
      const active =
        job.status === "launching" ||
        job.status === "running" ||
        job.status === "waiting_otp" ||
        job.status === "waiting_manual";
      const elapsed = Math.max(0, nowSec - (job.startedAt || nowSec));
      const sm = statusMeta(job.status);
      const otpBtn = job.confirmationCode
        ? `<button class="mini-pill-btn green" data-copy-otp="${esc(job.confirmationCode)}" title="Salin OTP verifikasi Gmail">OTP: ${esc(job.confirmationCode)}</button>`
        : "";
      const linkBtn = job.confirmationLink
        ? `<button class="mini-pill-btn gray" data-open-fwd-link="${esc(job.confirmationLink)}" title="Buka link verifikasi forwarding di browser">Buka Link</button>`
        : "";
      const actionBtn = active
        ? `<button class="mini-pill-btn red" data-cancel-forwarder="${esc(job.jobId)}" title="Hentikan proses forwarder">Stop</button>`
        : `<button class="mini-pill-btn gray" data-dismiss-forwarder="${esc(job.jobId)}" title="Tutup notifikasi">Tutup</button>`;

      return `
        <div class="login-job-pill ${sm.cls}">
          <div class="login-job-main">
            <div class="login-job-head">
              <span class="login-status-badge ${sm.cls}">${sm.label}</span>
              <strong>${esc(job.sourceEmail || job.directory)} → ${esc(job.targetEmail)}</strong>
              <span class="login-job-meta">(${esc(job.directory)} /u/${esc(job.authuser ?? 0)}${job.hasCreds ? " + Auth" : ""}) • ${elapsed}d</span>
            </div>
            <div class="login-job-step">${esc(job.step || "")}</div>
          </div>
          <div class="scan-job-btns">${otpBtn}${linkBtn}${actionBtn}</div>
        </div>
      `;
    })
    .join("");

  el.forwarderBar.innerHTML = `<div class="login-jobs-list">${rowsHtml}</div>`;
  el.forwarderBar.classList.remove("hidden");
}

function buildDisplayItems() {
  const splitMode = Boolean(state.settings.splitMultiAccounts);
  const standardItems = [];

  for (const p of state.profiles) {
    const plan = effectivePlanOf(p);
    const accounts = p.accounts || [];

    if (splitMode && accounts.length >= 2) {
      accounts.forEach((acc, idx) => {
        const agStatus = getAccountAgStatus(p.directory, acc.email);
        const slot = acc.sessionIndex !== null && acc.sessionIndex !== undefined ? acc.sessionIndex : idx;
        const label = acc.name || acc.email.split("@")[0] || p.name;
        standardItems.push({
          kind: "standard",
          splitAccount: true,
          id: `${p.directory}::${acc.email || idx}`,
          directory: p.directory,
          targetEmail: acc.email || "",
          targetAuthuser: slot,
          displayName: label,
          rawName: p.name,
          subtext: `${p.alias || p.name} (${p.directory}) | /u/${slot}`,
          folderLabel: `${p.directory} /u/${slot}`,
          accentColor: p.accentColor || "#3B82F6",
          authStatus: acc.status || p.authStatus || "logged_out",
          agStatus,
          agAppealed: isAccountAppealed(p.directory, acc.email),
          plan: effectiveSplitAccountPlan(p, acc, idx),
          detectedPlan: p.detectedPlan || "",
          accounts: [acc],
          parentAccountCount: accounts.length,
          pinned: p.pinned,
          group: p.group || "",
          note: p.note || "",
          proxyEnabled: Boolean(p.proxyEnabled),
          proxyRaw: p.proxyRaw || "",
          activeTime: p.activeTime || 0,
          lastLaunched: p.lastLaunched || 0,
          launchCount: p.launchCount || 0,
          raw: p,
        });
      });
    } else {
      const agStatus = getProfileAggregateAgStatus(p);
      const primaryAcc = accounts[0] || null;
      standardItems.push({
        kind: "standard",
        splitAccount: false,
        id: p.directory,
        directory: p.directory,
        targetEmail: primaryAcc ? primaryAcc.email : p.email || "",
        targetAuthuser:
          primaryAcc && primaryAcc.sessionIndex !== null && primaryAcc.sessionIndex !== undefined
            ? primaryAcc.sessionIndex
            : 0,
        displayName: p.alias || p.name,
        rawName: p.name,
        subtext: p.alias ? `${p.name} (${p.directory})` : p.directory,
        folderLabel: p.directory,
        accentColor: p.accentColor || "#3B82F6",
        authStatus: p.authStatus || "logged_out",
        agStatus,
        agAppealed: isProfileAppealed(p),
        plan,
        detectedPlan: p.detectedPlan || "",
        accounts,
        parentAccountCount: accounts.length,
        pinned: p.pinned,
        group: p.group || "",
        note: p.note || "",
        proxyEnabled: Boolean(p.proxyEnabled),
        proxyRaw: p.proxyRaw || "",
        activeTime: p.activeTime || 0,
        lastLaunched: p.lastLaunched || 0,
        launchCount: p.launchCount || 0,
        raw: p,
      });
    }
  }

  const customItems = state.customProfiles.map((cp) => {
    const accounts = cp.accounts || [];
    const primaryAcc = accounts[0] || null;
    const plan = effectivePlanOf(cp);
    const agStatus = getProfileAggregateAgStatus({
      directory: cp.id,
      email: cp.email || "",
      accounts,
    });
    const agAppealed = isProfileAppealed({
      directory: cp.id,
      email: cp.email || "",
      accounts,
    });
    const rawNote = cp.note || "";
    const isAutoProxyNote =
      rawNote.startsWith("Proxy: ") &&
      (cp.userDataDir || "").toLowerCase().includes("proxy_profiles");
    const cleanNote = isAutoProxyNote ? "" : rawNote;
    const cleanSubtext =
      cp.chromeName && cp.chromeName !== cp.name ? `${cp.chromeName} (Custom)` : "Custom";

    return {
      kind: "custom",
      splitAccount: false,
      id: cp.id,
      directory: cp.id,
      customUserDataDir: cp.userDataDir || "",
      targetEmail: primaryAcc ? primaryAcc.email : cp.email || "",
      targetAuthuser:
        primaryAcc && primaryAcc.sessionIndex !== null && primaryAcc.sessionIndex !== undefined
          ? primaryAcc.sessionIndex
          : 0,
      displayName: cp.name,
      rawName: cp.chromeName || cp.name,
      subtext: cleanSubtext,
      folderLabel: "Custom",
      accentColor: cp.accentColor || "#10B981",
      authStatus: cp.authStatus || "logged_out",
      agStatus,
      agAppealed,
      plan,
      detectedPlan: cp.detectedPlan || "",
      accounts,
      parentAccountCount: accounts.length,
      pinned: cp.pinned,
      group: cp.group || "",
      note: cleanNote,
      proxyEnabled: Boolean(cp.proxyEnabled),
      proxyRaw: cp.proxyRaw || "",
      activeTime: cp.activeTime || 0,
      lastLaunched: cp.lastLaunched || 0,
      launchCount: cp.launchCount || 0,
      raw: cp,
    };
  });

  return { standardItems, customItems };
}

function renderSidebarCountsAndGroups() {
  const { standardItems, customItems } = buildDisplayItems();
  const allItems = [...standardItems, ...customItems];

  const allCount = allItems.length;
  const pinnedCount = allItems.filter((p) => p.pinned).length;
  const recentCount = allItems.filter((p) => p.launchCount > 0 || p.activeTime > 0).length;

  const withProxyCount = allItems.filter((i) => i.proxyEnabled).length;
  const agActiveCount = allItems.filter((i) => i.agStatus === "active").length;
  const agSuspendedCount = allItems.filter((i) => i.agStatus === "suspended").length;
  const agUncheckedCount = allItems.filter(
    (i) => i.authStatus === "logged_in" && i.agStatus !== "active" && i.agStatus !== "suspended"
  ).length;

  const loggedInCount = allItems.filter((i) => i.authStatus === "logged_in").length;
  const pausedCount = allItems.filter((i) => i.authStatus === "paused").length;
  const loggedOutCount = allItems.filter((i) => i.authStatus === "logged_out").length;
  const paidPlanCount = allItems.filter((i) => isPaidPlan(i.plan)).length;
  const multiCount =
    state.profiles.filter((p) => (p.accounts || []).length >= 2).length +
    state.customProfiles.filter((cp) => (cp.accounts || []).length >= 2).length;

  el.countAll.textContent = String(allCount);
  el.countPinned.textContent = String(pinnedCount);
  el.countRecent.textContent = String(recentCount);
  el.countCustom.textContent = String(customItems.length);
  if (el.countWithProxy) el.countWithProxy.textContent = String(withProxyCount);
  if (el.countAuth2fa) {
    el.countAuth2fa.textContent = String((state.totpEntries || []).length);
  }
  if (el.countOtpOrders) {
    const waitingCnt = (state.otpActiveOrders || []).filter(
      (o) => !o.received && !String(o.status || "").toLowerCase().includes("cancel") && String(o.status || "").toLowerCase() !== "done"
    ).length;
    el.countOtpOrders.textContent = String(waitingCnt);
  }
  if (el.btnOpenAuth2fa) {
    const isAuthActive = state.activeFilter === "authenticator";
    el.btnOpenAuth2fa.classList.toggle("active", isAuthActive);
    el.btnOpenAuth2fa.setAttribute("aria-pressed", isAuthActive ? "true" : "false");
  }
  el.countAgActive.textContent = String(agActiveCount);
  el.countAgSuspended.textContent = String(agSuspendedCount);
  el.countAgUnchecked.textContent = String(agUncheckedCount);
  el.countLoggedIn.textContent = String(loggedInCount);
  el.countPaused.textContent = String(pausedCount);
  el.countLoggedOut.textContent = String(loggedOutCount);
  el.countPaidPlan.textContent = String(paidPlanCount);
  el.countMultiAccount.textContent = String(multiCount);

  document.querySelectorAll(".sidebar .nav-item[data-filter]").forEach((btn) => {
    btn.classList.toggle("active", btn.getAttribute("data-filter") === state.activeFilter);
    const titleNode = btn.querySelector(".nav-title");
    const badgeNode = btn.querySelector(".nav-badge");
    if (badgeNode) {
      badgeNode.classList.toggle("badge-zero", badgeNode.textContent.trim() === "0");
    }
    if (titleNode && badgeNode) {
      btn.title = `${titleNode.textContent.trim()} (${badgeNode.textContent.trim()})`;
    }
  });

  if (state.groups.length === 0) {
    el.groupList.innerHTML = `<div class="group-empty-hint">Belum ada grup. Klik + untuk mengelompokkan profil.</div>`;
    return;
  }

  el.groupList.innerHTML = state.groups
    .map((groupName) => {
      const count =
        state.profiles.filter((p) => p.group.toLowerCase() === groupName.toLowerCase()).length +
        state.customProfiles.filter((p) => p.group.toLowerCase() === groupName.toLowerCase()).length;
      const filterKey = `group:${groupName}`;
      const isActive = state.activeFilter === filterKey;
      return `
        <div class="group-row">
          <button class="nav-item ${isActive ? "active" : ""}" data-group-filter="${esc(groupName)}" title="${esc(groupName)} (${count})">
            <span class="nav-icon">${ICONS.tag}</span>
            <span class="nav-title">${esc(groupName)}</span>
            <span class="nav-badge ${count === 0 ? "badge-zero" : ""}">${count}</span>
          </button>
          <button class="group-delete-btn" data-delete-group="${esc(groupName)}" title="Hapus grup ${esc(groupName)}">
            ${ICONS.trash}
          </button>
        </div>
      `;
    })
    .join("");
}

function naturalDirCompare(a, b) {
  if (a === "Default" && b !== "Default") return -1;
  if (b === "Default" && a !== "Default") return 1;
  return a.localeCompare(b, undefined, { numeric: true, sensitivity: "base" });
}

function getCombinedItems() {
  const { standardItems, customItems } = buildDisplayItems();
  let list = [...standardItems, ...customItems];

  if (state.activeFilter === "pinned") {
    list = list.filter((i) => i.pinned);
  } else if (state.activeFilter === "recent") {
    list = list.filter((i) => i.launchCount > 0 || i.activeTime > 0);
  } else if (state.activeFilter === "custom") {
    list = customItems;
  } else if (state.activeFilter === "with_proxy") {
    list = list.filter((i) => i.proxyEnabled);
  } else if (state.activeFilter === "ag_active") {
    list = list.filter((i) => i.agStatus === "active");
  } else if (state.activeFilter === "ag_suspended") {
    list = list.filter((i) => i.agStatus === "suspended");
  } else if (state.activeFilter === "ag_unchecked") {
    list = list.filter(
      (i) => i.authStatus === "logged_in" && i.agStatus !== "active" && i.agStatus !== "suspended"
    );
  } else if (state.activeFilter === "logged_in") {
    list = list.filter((i) => i.authStatus === "logged_in");
  } else if (state.activeFilter === "paused") {
    list = list.filter((i) => i.authStatus === "paused");
  } else if (state.activeFilter === "logged_out") {
    list = list.filter((i) => i.authStatus === "logged_out");
  } else if (state.activeFilter === "paid_plan") {
    list = list.filter((i) => isPaidPlan(i.plan));
  } else if (state.activeFilter === "multi_account") {
    list = list.filter((i) => i.parentAccountCount >= 2);
  } else if (state.activeFilter.startsWith("group:")) {
    const g = state.activeFilter.slice(6).toLowerCase();
    list = list.filter((i) => i.group.toLowerCase() === g);
  }

  const q = state.search.trim().toLowerCase();
  if (q) {
    list = list.filter((item) => {
      const accountText = item.accounts
        .map((a) => {
          const ag = getAccountAgStatus(item.directory, a.email);
          return `${a.email} ${a.name} ${a.hostedDomain} ${authLabel(a.status)} ${agLabel(ag)} ${ag}`;
        })
        .join(" ");
      const statusText = item.authStatus ? `${item.authStatus} ${authLabel(item.authStatus)}` : "custom";
      const agText = `${item.agStatus} ${agLabel(item.agStatus)} ${item.agStatus === "active" ? "hidup" : ""}`;
      const proxyText = item.proxyEnabled ? `proxy aktif ${maskProxyPreview(item.proxyRaw)}` : "";
      const hay = [
        item.displayName,
        item.rawName,
        item.subtext,
        item.folderLabel,
        item.group,
        item.note,
        item.plan,
        statusText,
        agText,
        proxyText,
        accountText,
      ]
        .join(" ")
        .toLowerCase();
      return hay.includes(q);
    });
  }

  const sortBy = state.settings.sortBy || "recent";
  list.sort((a, b) => {
    if (state.activeFilter !== "recent" && a.pinned !== b.pinned) {
      return a.pinned ? -1 : 1;
    }
    if (sortBy === "ag_active") {
      const diff = agSortRankActiveFirst(a.agStatus) - agSortRankActiveFirst(b.agStatus);
      if (diff !== 0) return diff;
      return naturalDirCompare(a.folderLabel, b.folderLabel);
    }
    if (sortBy === "ag_suspended") {
      const diff = agSortRankSuspendedFirst(a.agStatus) - agSortRankSuspendedFirst(b.agStatus);
      if (diff !== 0) return diff;
      return naturalDirCompare(a.folderLabel, b.folderLabel);
    }
    if (sortBy === "plan") {
      const diff = planSortRank(a.plan) - planSortRank(b.plan);
      if (diff !== 0) return diff;
      return authSortRank(a.authStatus) - authSortRank(b.authStatus);
    }
    if (sortBy === "auth") {
      const diff = authSortRank(a.authStatus) - authSortRank(b.authStatus);
      if (diff !== 0) return diff;
      return b.accounts.length - a.accounts.length;
    }
    if (sortBy === "accounts") {
      if (b.parentAccountCount !== a.parentAccountCount) {
        return b.parentAccountCount - a.parentAccountCount;
      }
      return naturalDirCompare(a.folderLabel, b.folderLabel);
    }
    if (sortBy === "name_asc") {
      return a.displayName.localeCompare(b.displayName, undefined, { numeric: true, sensitivity: "base" });
    }
    if (sortBy === "name_desc") {
      return b.displayName.localeCompare(a.displayName, undefined, { numeric: true, sensitivity: "base" });
    }
    if (sortBy === "folder") {
      return naturalDirCompare(a.folderLabel, b.folderLabel);
    }
    if (sortBy === "frequent") {
      if (b.launchCount !== a.launchCount) return b.launchCount - a.launchCount;
      return b.lastLaunched - a.lastLaunched;
    }
    const scoreA = Math.max(a.lastLaunched, a.activeTime);
    const scoreB = Math.max(b.lastLaunched, b.activeTime);
    if (scoreB !== scoreA) return scoreB - scoreA;
    return naturalDirCompare(a.folderLabel, b.folderLabel);
  });

  return list;
}

function collectTargetsFromItems(items, onlyUnchecked = false) {
  const targets = [];
  const seen = new Set();

  for (const item of items) {
    const customDir = item.kind === "custom" ? item.customUserDataDir || "" : "";
    // Skip profiles/accounts that are NOT actively logged in (skip BOTH logged_out and paused)
    if (item.splitAccount) {
      if (item.authStatus !== "logged_in" || !item.targetEmail) continue;
      const ag = getAccountAgStatus(item.directory, item.targetEmail);
      if (onlyUnchecked && (ag === "active" || ag === "suspended")) continue;
      const k = agKey(item.directory, item.targetEmail);
      if (seen.has(k)) continue;
      seen.add(k);
      targets.push({
        directory: item.directory,
        profileName: item.displayName,
        rawProfileName: item.rawName || item.displayName,
        email: item.targetEmail,
        authuser: item.targetAuthuser,
        customUserDataDir: customDir,
      });
    } else {
      if (item.authStatus !== "logged_in") continue;
      const accounts = (item.accounts || []).filter(
        (a) => a.status === "logged_in" && a.email && a.email.trim() !== ""
      );
      if (accounts.length > 0) {
        accounts.forEach((acc, idx) => {
          const ag = getAccountAgStatus(item.directory, acc.email);
          if (onlyUnchecked && (ag === "active" || ag === "suspended")) return;
          const k = agKey(item.directory, acc.email);
          if (seen.has(k)) return;
          seen.add(k);
          targets.push({
            directory: item.directory,
            profileName: item.displayName,
            rawProfileName: item.rawName || item.displayName,
            email: acc.email,
            authuser:
              acc.sessionIndex !== null && acc.sessionIndex !== undefined ? acc.sessionIndex : idx,
            customUserDataDir: customDir,
          });
        });
      } else if (item.targetEmail && item.targetEmail.trim() !== "") {
        const ag = getAccountAgStatus(item.directory, item.targetEmail);
        if (onlyUnchecked && (ag === "active" || ag === "suspended")) continue;
        const k = agKey(item.directory, item.targetEmail);
        if (seen.has(k)) continue;
        seen.add(k);
        targets.push({
          directory: item.directory,
          profileName: item.displayName,
          rawProfileName: item.rawName || item.displayName,
          email: item.targetEmail,
          authuser: 0,
          customUserDataDir: customDir,
        });
      }
    }
  }
  return targets;
}

function isItemDeletable(item) {
  return item.kind === "custom" || (!item.splitAccount && item.directory.toLowerCase() !== "default");
}

function selectionKeyOf(item) {
  return `${item.kind}::${item.kind === "custom" ? item.id : item.directory}`;
}

function isItemLoggedOut(item) {
  return (item?.authStatus || "logged_out") === "logged_out";
}

function getSelectedVisibleItems(items) {
  return items.filter((i) => isItemDeletable(i) && state.selectedProfiles.has(selectionKeyOf(i)));
}

function renderSelectionBar(items) {
  if (!el.selectionBar) return;
  const deletable = (items || []).filter(isItemDeletable);
  if (deletable.length === 0) {
    el.selectionBar.classList.add("hidden");
    el.selectionBar.classList.remove("has-selection");
    el.selectionBar.innerHTML = "";
    return;
  }

  const selected = deletable.filter((i) => state.selectedProfiles.has(selectionKeyOf(i)));
  const nonLogoutSelected = selected.filter((i) => !isItemLoggedOut(i));
  const visibleLogout = deletable.filter(isItemLoggedOut);
  const allChecked = selected.length === deletable.length;

  const statusBadge =
    selected.length === 0
      ? ""
      : nonLogoutSelected.length > 0
      ? `<span class="sel-warn-pill">⚠️ ${nonLogoutSelected.length} bukan Logout</span>`
      : `<span class="sel-ok-pill">Semua Logout</span>`;

  const rightActions =
    selected.length > 0
      ? `
        <button type="button" class="mini-pill-btn gray" id="btnClearSelection">Batal Pilih</button>
        <button type="button" class="btn-danger btn-bulk-delete" id="btnDeleteSelected">${ICONS.trash}<span>Hapus Terpilih (${selected.length})</span></button>
      `
      : visibleLogout.length > 0 && visibleLogout.length < deletable.length
      ? `<button type="button" class="mini-pill-btn gray" id="btnSelectLogoutOnly">Pilih yang Logout (${visibleLogout.length})</button>`
      : "";

  el.selectionBar.innerHTML = `
    <div class="selection-bar-left">
      <label for="chkSelectAllFiltered" class="select-all-wrap">
        <input type="checkbox" id="chkSelectAllFiltered" class="select-checkbox" ${allChecked ? "checked" : ""} />
        <span>Pilih Semua (${deletable.length})</span>
      </label>
      ${selected.length > 0 ? `<span class="sel-count-pill"><strong>${selected.length}</strong> dipilih</span>` : ""}
      ${statusBadge}
    </div>
    <div class="selection-bar-right">${rightActions}</div>
  `;

  const chk = el.selectionBar.querySelector("#chkSelectAllFiltered");
  if (chk) {
    chk.indeterminate = selected.length > 0 && selected.length < deletable.length;
  }
  el.selectionBar.classList.toggle("has-selection", selected.length > 0);
  el.selectionBar.classList.remove("hidden");
}

function renderContextBanner(visibleCount) {
  if (state.activeFilter.startsWith("group:")) {
    const groupName = state.activeFilter.slice(6);
    el.contextBanner.innerHTML = `
      <div class="context-banner-info">
        <span>Grup aktif:</span>
        <strong>${esc(groupName)}</strong>
        <span>(${visibleCount} item)</span>
      </div>
      <div style="display:flex;gap:8px;">
        <button class="btn-secondary" id="btnScanVisibleBanner">${ICONS.radar}<span>Scan AG Grup Ini</span></button>
        <button class="btn-primary" id="btnLaunchGroup" data-launch-group="${esc(groupName)}">${ICONS.play}<span>Buka Semua di Grup</span></button>
      </div>
    `;
    el.contextBanner.classList.remove("hidden");
  } else if (state.activeFilter === "custom") {
    el.contextBanner.innerHTML = `
      <div class="context-banner-info">
        <strong>Profil Custom (--user-data-dir)</strong>
        <span>untuk folder Chrome portable atau terpisah</span>
      </div>
      <button class="btn-primary" id="btnAddCustomProfile">${ICONS.plus}<span>Tambah Profil Custom</span></button>
    `;
    el.contextBanner.classList.remove("hidden");
  } else if (state.activeFilter === "multi_account") {
    const splitOn = Boolean(state.settings.splitMultiAccounts);
    el.contextBanner.innerHTML = `
      <div class="context-banner-info">
        <strong>Profil Multi-Akun (2+ akun Google dalam 1 profil)</strong>
        <span>(${visibleCount} item tampil${splitOn ? " — Mode Pisah per Akun aktif" : ""})</span>
      </div>
      <button class="btn-primary" id="btnBannerToggleSplit">${ICONS.split}<span>${splitOn ? "Gabungkan per Profil" : "Pisahkan Jadi Kartu per Akun"}</span></button>
    `;
    el.contextBanner.classList.remove("hidden");
  } else if (state.activeFilter === "ag_unchecked") {
    el.contextBanner.innerHTML = `
      <div class="context-banner-info">
        <strong>Akun Antigravity Belum Dicek</strong>
        <span>(${visibleCount} item siap dipindai 3 paralel)</span>
      </div>
      <button class="btn-scan" id="btnScanVisibleBanner">${ICONS.radar}<span>Scan Semua Belum Dicek</span></button>
    `;
    el.contextBanner.classList.remove("hidden");
  } else if (state.settings.splitMultiAccounts) {
    el.contextBanner.innerHTML = `
      <div class="context-banner-info">
        <strong>Mode Pisah per Akun Aktif</strong>
        <span>Profil berisi 2-5 akun ditampilkan sebagai kartu terpisah masing-masing (${visibleCount} kartu)</span>
      </div>
      <button class="btn-secondary" id="btnBannerToggleSplit">Kembali ke Mode Profil</button>
    `;
    el.contextBanner.classList.remove("hidden");
  } else {
    el.contextBanner.classList.add("hidden");
    el.contextBanner.innerHTML = "";
  }
}

function renderAvatarHtml(item) {
  const avatarUrl = state.avatars.get(item.directory) || null;
  const attr = `data-avatar-dir="${esc(item.directory)}"`;
  const inner = avatarUrl
    ? `<img src="${avatarUrl}" alt="" loading="lazy" />`
    : esc(initialsOf(item.displayName));
  return `<div class="avatar" ${attr}>${inner}</div>`;
}

function renderAgPillHtml(item) {
  if (item.authStatus === "logged_out") return "";
  if (item.agStatus === "active") {
    return `<button class="ag-pill ag-pill-active" data-action="cycle-ag" data-dir="${esc(item.directory)}" data-email="${esc(item.targetEmail)}" data-current="active" title="Antigravity Aktif (klik untuk ubah status manual)">AG Aktif</button>`;
  }
  if (item.agStatus === "suspended") {
    const lbl = item.agAppealed ? "AG Suspend • Appealed" : "AG Suspend";
    return `<button class="ag-pill ag-pill-suspended" data-action="cycle-ag" data-dir="${esc(item.directory)}" data-email="${esc(item.targetEmail)}" data-current="suspended" title="Antigravity Suspend (klik untuk ubah status manual)">${lbl}</button>`;
  }
  if (item.agStatus === "need_manual") {
    return `<button class="ag-pill ag-pill-manual" data-action="cycle-ag" data-dir="${esc(item.directory)}" data-email="${esc(item.targetEmail)}" data-current="need_manual" title="Perlu cek manual (klik untuk set Aktif/Suspend)">AG Cek</button>`;
  }
  return "";
}

function renderBadgeStripHtml(item) {
  const statusPill = `<span class="auth-pill auth-${esc(item.authStatus)}" title="${esc(authTooltip(item))}">${esc(authLabel(item.authStatus))}</span>`;
  const agPill = renderAgPillHtml(item);
  const planPill = item.plan
    ? `<span class="plan-pill ${planStyleClass(item.plan)}" title="${item.raw.planOverride ? "Plan diatur manual" : "Plan terdeteksi dari Chrome"}">${esc(item.plan)}</span>`
    : "";
  const multiPill =
    !item.splitAccount && item.accounts.length >= 2
      ? `<span class="multi-badge" title="Profil ini memuat ${item.accounts.length} akun Google">${item.accounts.length} Akun</span>`
      : "";
  const fwd = getAccountForwarder(item.directory, item.targetEmail);
  const fwdPill =
    fwd && fwd.targetEmail
      ? `<button class="fwd-pill ${fwd.status === "configured" ? "fwd-pill-ok" : "fwd-pill-pending"}" data-action="forwarder" data-kind="${item.kind}" data-id="${esc(item.directory)}" data-email="${esc(item.targetEmail || "")}" data-slot="${esc(item.targetAuthuser ?? 0)}" title="Forwarder Gmail: ${esc(fwd.targetEmail)} (${fwd.status === "configured" ? "Aktif" : "Menunggu konfirmasi"}) — klik untuk buka panel">→ ${esc(fwd.targetEmail)}</button>`
      : "";

  return `<div class="badge-strip">${statusPill}${agPill}${planPill}${multiPill}${fwdPill}</div>`;
}

function renderAccountItemHtml(directory, profileName, acc, idx, showSplitPhysical) {
  const isOut = acc.status === "logged_out";
  const ag = getAccountAgStatus(directory, acc.email);
  const agClass = ag === "active" ? "acct-ag-active" : ag === "suspended" ? "acct-ag-suspended" : "";
  const slot = acc.sessionIndex !== null && acc.sessionIndex !== undefined ? acc.sessionIndex : idx;
  const slotHtml = acc.sessionIndex !== null && acc.sessionIndex !== undefined
    ? `<span class="acct-slot">/u/${acc.sessionIndex}</span>`
    : "";

  let stateTag = "";
  if (ag === "suspended") {
    const appealed = isAccountAppealed(directory, acc.email);
    stateTag = `<span class="acct-state-tag logged_out">${appealed ? "Appealed" : "Suspend"}</span>`;
  } else if (acc.status === "paused") {
    stateTag = `<span class="acct-state-tag paused">Paused</span>`;
  } else if (acc.status === "logged_out") {
    stateTag = `<span class="acct-state-tag logged_out">Logout</span>`;
  }

  const titleParts = [
    acc.name ? `${acc.name} (${acc.email})` : acc.email,
    `Auth: ${authLabel(acc.status)}`,
    ag ? `Antigravity: ${agLabel(ag)}` : "Antigravity: Belum dicek",
  ];

  const splitBtn = showSplitPhysical
    ? `<button class="acct-mini-btn" data-action="split-physical" data-email="${esc(acc.email)}" title="Pisahkan ${esc(acc.email)} ke profil Chrome baru">${ICONS.split}</button>`
    : "";

  const copyBtn =
    acc.email && acc.email.trim()
      ? `<button class="acct-copy-btn" data-action="copy-email" data-email="${esc(acc.email)}" title="Salin ${esc(acc.email)}">${ICONS.copy}</button>`
      : "";

  return `
    <div class="account-item ${isOut ? "acct-item-out" : ""} ${agClass}" title="${esc(titleParts.join(" | "))}">
      <span class="acct-dot ${esc(acc.status)}"></span>
      <span class="acct-email">${esc(acc.email || acc.name || "Akun Google")}</span>
      ${slotHtml}
      ${stateTag}
      ${
        acc.status === "logged_in"
          ? `<span class="acct-mini-actions">
               <button class="acct-mini-btn" data-action="scan-single-account" data-dir="${esc(directory)}" data-profile-name="${esc(profileName)}" data-email="${esc(acc.email)}" data-slot="${slot}" title="Cek Antigravity akun ini">${ICONS.radar}</button>
               <button class="acct-mini-btn" data-action="cycle-ag" data-dir="${esc(directory)}" data-email="${esc(acc.email)}" data-current="${esc(ag)}" title="Ubah status AG (Aktif / Suspend)">${ICONS.shieldCheck}</button>
               ${splitBtn}
             </span>`
          : ""
      }
      ${copyBtn}
    </div>
  `;
}

async function copyTextToClipboard(text) {
  const clean = String(text || "").trim();
  if (!clean) return false;
  if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
    try {
      await navigator.clipboard.writeText(clean);
      return true;
    } catch {
      // Fallback below
    }
  }
  try {
    const ta = document.createElement("textarea");
    ta.value = clean;
    ta.setAttribute("readonly", "");
    ta.style.position = "fixed";
    ta.style.top = "-9999px";
    ta.style.left = "-9999px";
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand("copy");
    ta.remove();
    return ok;
  } catch {
    return false;
  }
}

async function handleCopyEmail(email, btnEl) {
  const clean = String(email || "").trim();
  if (!clean) return;
  const ok = await copyTextToClipboard(clean);
  if (!ok) {
    showToast("Gagal menyalin email ke clipboard", "error");
    return;
  }
  showToast(`Email disalin: ${clean}`, "success");
  if (btnEl) {
    btnEl.classList.add("copied");
    btnEl.innerHTML = ICONS.check;
    if (btnEl._copyTimer) clearTimeout(btnEl._copyTimer);
    btnEl._copyTimer = setTimeout(() => {
      btnEl.classList.remove("copied");
      btnEl.innerHTML = ICONS.copy;
      btnEl._copyTimer = null;
    }, 1200);
  }
}

function renderAccountsBoxHtml(item, maxCollapsed = 3) {
  const accounts = item.accounts || [];
  if (accounts.length === 0) {
    return `<div class="accounts-box"><div class="acct-empty">Tidak ada akun Google login</div></div>`;
  }

  const expanded = state.expandedAccounts.has(item.id);
  const visible = expanded ? accounts : accounts.slice(0, maxCollapsed);
  const hiddenCount = accounts.length - visible.length;
  const showSplit = item.parentAccountCount >= 2;

  const toggleBtn =
    accounts.length > maxCollapsed
      ? `<button class="acct-more-btn" data-action="toggle-accounts" data-id="${esc(item.id)}">${
          expanded ? "Ringkas daftar akun" : `+${hiddenCount} akun lainnya`
        }</button>`
      : "";

  return `
    <div class="accounts-box">
      ${visible
        .map((acc, idx) => renderAccountItemHtml(item.directory, item.displayName, acc, idx, showSplit))
        .join("")}
      ${toggleBtn}
    </div>
  `;
}

function renderActionsHtml(item) {
  const pinClass = item.pinned ? "pinned" : "";
  const pinIcon = item.pinned ? ICONS.starFilled : ICONS.star;
  const pinTitle = item.pinned ? "Lepas dari Favorit" : "Sematkan ke Favorit";

  const scanBtn =
    item.authStatus === "logged_in"
      ? `<button class="card-action-btn" data-action="scan-item" data-id="${esc(item.id)}" title="Cek Antigravity akun login ini">${ICONS.radar}</button>`
      : "";

  const fwd = getAccountForwarder(item.directory, item.targetEmail);
  const forwardBtn =
    item.authStatus === "logged_in"
      ? `<button class="card-action-btn ${fwd?.status === "configured" ? "forwarder-on" : ""}" data-action="forwarder" data-kind="${item.kind}" data-id="${esc(item.directory)}" data-email="${esc(item.targetEmail || "")}" data-slot="${esc(item.targetAuthuser ?? 0)}" title="${
          fwd?.targetEmail
            ? `Auto-Forward Gmail ke ${esc(fwd.targetEmail)} (${fwd.status === "configured" ? "Aktif" : "Pending"})`
            : "Auto-Forward Gmail (OTP & link via mail.devcurl.me)"
        }">${ICONS.forward}</button>`
      : "";

  const splitBtn =
    item.kind === "standard" && item.splitAccount && item.targetEmail
      ? `<button class="card-action-btn" data-action="split-physical" data-email="${esc(item.targetEmail)}" title="Pisahkan akun ini ke folder Profil Chrome baru">${ICONS.split}</button>`
      : "";

  const deleteBtn =
    item.kind === "custom"
      ? `<button class="card-action-btn danger" data-action="delete-custom" data-id="${esc(item.id)}" title="Hapus profil custom">${ICONS.trash}</button>`
      : !item.splitAccount && item.directory.toLowerCase() !== "default"
      ? `<button class="card-action-btn danger" data-action="delete-standard" data-id="${esc(item.directory)}" title="Hapus profil Chrome ini">${ICONS.trash}</button>`
      : "";

  const proxyBtn = `<button class="card-action-btn ${item.proxyEnabled ? "proxy-on" : "proxy-off"}" data-action="toggle-proxy" data-kind="${item.kind}" data-id="${esc(item.directory)}" title="${
    item.proxyEnabled
      ? `Proxy HIJAU (Aktif${item.proxyRaw ? `: ${maskProxyPreview(item.proxyRaw)}` : ""}) — klik untuk matikan`
      : "Proxy BIRU (Nonaktif) — klik untuk aktifkan"
  }">${ICONS.globe}</button>`;

  return `
    <div class="card-actions">
      ${proxyBtn}
      ${scanBtn}
      ${forwardBtn}
      ${splitBtn}
      <button class="card-action-btn ${pinClass}" data-action="pin" data-kind="${item.kind}" data-id="${esc(item.directory)}" title="${pinTitle}">${pinIcon}</button>
      <button class="card-action-btn" data-action="incognito" data-kind="${item.kind}" data-id="${esc(item.directory)}" title="Buka Mode Incognito">${ICONS.incognito}</button>
      <button class="card-action-btn" data-action="folder" data-kind="${item.kind}" data-id="${esc(item.directory)}" title="Buka Folder Profil">${ICONS.folder}</button>
      <button class="card-action-btn" data-action="edit" data-kind="${item.kind}" data-id="${esc(item.directory)}" data-email="${item.splitAccount ? esc(item.targetEmail || "") : ""}" title="Edit Plan, Status AG, Grup & Pengaturan">${ICONS.edit}</button>
      ${deleteBtn}
    </div>
  `;
}

const TOTP_RING_CIRCUMFERENCE = 2 * Math.PI * 14;

function formatTotpSix(code) {
  const clean = String(code || "").replace(/\s+/g, "");
  if (clean.length === 6) return `${clean.slice(0, 3)} ${clean.slice(3)}`;
  return clean || "--- ---";
}

function currentTotpRemaining() {
  return 30 - (Math.floor(Date.now() / 1000) % 30);
}

function currentTotpPeriod() {
  return Math.floor(Date.now() / 1000 / 30);
}

async function refreshTotpCodes() {
  try {
    const list = await invoke("get_totp_live_codes");
    const map = {};
    for (const item of list || []) {
      if (item && item.id) {
        map[item.id] = item;
      }
    }
    state.totpCodes = map;
    state.totpLastPeriod = currentTotpPeriod();
    patchAuth2faLiveDisplay();
  } catch {
    // Non-fatal
  }
}

let totpQuickReqSeq = 0;
async function updateTotpQuickPreview(rawInput) {
  state.totpQuickInput = rawInput;
  const trimmed = String(rawInput || "").trim();
  const reqId = ++totpQuickReqSeq;
  if (!trimmed) {
    state.totpQuickPreview = null;
    state.totpQuickError = "";
    renderTotpQuickResultHtml();
    return;
  }
  try {
    const res = await invoke("preview_totp_input", { raw: trimmed });
    if (reqId !== totpQuickReqSeq) return;
    state.totpQuickPreview = res;
    state.totpQuickError = "";
  } catch (err) {
    if (reqId !== totpQuickReqSeq) return;
    state.totpQuickPreview = null;
    state.totpQuickError = String(err || "Secret 2FA tidak valid");
  }
  renderTotpQuickResultHtml();
}

function renderTotpQuickResultHtml() {
  const box = el.auth2faView?.querySelector("#totpQuickResult");
  if (!box) return;
  if (!state.totpQuickInput.trim()) {
    box.className = "auth2fa-quick-result hidden";
    box.innerHTML = "";
    return;
  }
  if (state.totpQuickError) {
    box.className = "auth2fa-quick-result is-error";
    box.textContent = state.totpQuickError;
    return;
  }
  if (!state.totpQuickPreview) {
    box.className = "auth2fa-quick-result hidden";
    box.innerHTML = "";
    return;
  }
  const rem = currentTotpRemaining();
  const expClass = rem <= 5 ? "is-expiring" : "";
  const suggested = [state.totpQuickPreview.suggestedIssuer, state.totpQuickPreview.suggestedName]
    .filter(Boolean)
    .join(" — ");
  box.className = "auth2fa-quick-result";
  box.innerHTML = `
    <span class="auth2fa-quick-code ${expClass}" data-totp-quick-code="1">${esc(formatTotpSix(state.totpQuickPreview.code))}</span>
    <span class="auth2fa-quick-meta" data-totp-rem-text="1">${rem}s</span>
    ${suggested ? `<span class="auth2fa-quick-meta">(${esc(suggested)})</span>` : ""}
    <div style="margin-left:auto;display:flex;gap:6px;flex-wrap:wrap;">
      <button type="button" class="mini-pill-btn gray" id="btnTotpQuickCopy">Salin</button>
      <button type="button" class="mini-pill-btn green" id="btnTotpQuickSave">Simpan + Beri Nama</button>
    </div>
  `;
}

function patchAuth2faLiveDisplay() {
  const rem = currentTotpRemaining();
  const expiring = rem <= 5;
  const offset = TOTP_RING_CIRCUMFERENCE * (1 - rem / 30);

  if (el.auth2faView && !el.auth2faView.classList.contains("hidden")) {
    el.auth2faView.querySelectorAll("[data-totp-code-text]").forEach((node) => {
      const id = node.getAttribute("data-totp-code-text") || "";
      const info = state.totpCodes[id];
      node.textContent = info && info.valid ? formatTotpSix(info.code) : "INVALID";
    });
    el.auth2faView.querySelectorAll("[data-totp-copy]").forEach((btn) => {
      btn.classList.toggle("is-expiring", expiring);
    });
    el.auth2faView.querySelectorAll("[data-totp-rem-text]").forEach((node) => {
      node.textContent = `${rem}s`;
    });
    el.auth2faView.querySelectorAll("[data-totp-ring-wrap]").forEach((wrap) => {
      wrap.classList.toggle("is-expiring", expiring);
    });
    el.auth2faView.querySelectorAll("[data-totp-ring-progress]").forEach((circle) => {
      circle.setAttribute("stroke-dashoffset", offset.toFixed(2));
    });
    const quickCodeNode = el.auth2faView.querySelector("[data-totp-quick-code]");
    if (quickCodeNode && state.totpQuickPreview) {
      quickCodeNode.textContent = formatTotpSix(state.totpQuickPreview.code);
      quickCodeNode.classList.toggle("is-expiring", expiring);
    }
  }

  const modalBox = el.modalDialog?.querySelector("#totpModalPreview");
  if (modalBox && state.totpModalActive?.preview) {
    const codeEl = modalBox.querySelector("[data-totp-modal-code]");
    const remEl = modalBox.querySelector("[data-totp-modal-rem]");
    if (codeEl) codeEl.textContent = formatTotpSix(state.totpModalActive.preview.code);
    if (remEl) remEl.textContent = `${rem}s`;
  }
}

function renderAuth2faView() {
  if (!el.auth2faView) return;
  const q = state.search.trim().toLowerCase();
  const entries = [...(state.totpEntries || [])]
    .filter((entry) => {
      if (!q) return true;
      const hay = `${entry.name || ""} ${entry.issuer || ""}`.toLowerCase();
      return hay.includes(q);
    })
    .sort((a, b) => {
      if (Boolean(a.pinned) !== Boolean(b.pinned)) return a.pinned ? -1 : 1;
      return String(a.name || "").localeCompare(String(b.name || ""), undefined, {
        numeric: true,
        sensitivity: "base",
      });
    });

  const rem = currentTotpRemaining();
  const expiring = rem <= 5;
  const offset = (TOTP_RING_CIRCUMFERENCE * (1 - rem / 30)).toFixed(2);
  const circ = TOTP_RING_CIRCUMFERENCE.toFixed(2);
  const prevQuickFocused = document.activeElement?.id === "totpQuickSecret";
  const prevSelStart = prevQuickFocused ? document.activeElement.selectionStart : null;

  let listHtml = "";
  if (entries.length === 0) {
    listHtml = `
      <div class="auth2fa-empty">
        <h3>${q ? "Tidak ada akun 2FA yang cocok" : "Belum ada akun 2FA tersimpan"}</h3>
        <p>${
          q
            ? `Pencarian "${esc(state.search)}" tidak menemukan akun 2FA.`
            : "Tambahkan secret 2FA (Base32, otpauth://, atau email|password|2fa) agar ChromeBox bisa membuat kode 6 digit otomatis seperti Google Authenticator."
        }</p>
        ${
          q
            ? `<button type="button" class="btn-secondary" id="btnTotpResetSearch">Bersihkan Pencarian</button>`
            : `<div class="auth2fa-empty-actions">
                <button type="button" class="btn-primary" id="btnAddTotpEmpty">${ICONS.plus}<span>Tambah 2FA</span></button>
                <button type="button" class="btn-secondary" id="btnImportTotpEmpty">Import dari Profil</button>
              </div>`
        }
      </div>
    `;
  } else {
    listHtml = `
      <div class="auth2fa-grid">
        ${entries
          .map((entry) => {
            const info = state.totpCodes[entry.id];
            const codeDisplay = info && info.valid ? formatTotpSix(info.code) : "--- ---";
            const pinTitle = entry.pinned ? "Lepas sematan 2FA" : "Sematkan 2FA ke atas";
            return `
              <article class="auth2fa-card ${entry.pinned ? "is-pinned" : ""}">
                <div class="auth2fa-card-head">
                  <div class="auth2fa-avatar" aria-hidden="true">${esc(initialsOf(entry.name || entry.issuer || "2F"))}</div>
                  <div class="auth2fa-titles">
                    <div class="auth2fa-name" title="${esc(entry.name)}">${esc(entry.name)}</div>
                    ${entry.issuer ? `<span class="auth2fa-issuer">${esc(entry.issuer)}</span>` : ""}
                  </div>
                  <div class="auth2fa-card-actions">
                    <button type="button" class="card-action-btn ${entry.pinned ? "pinned" : ""}" data-totp-pin="${esc(entry.id)}" title="${pinTitle}" aria-label="${entry.pinned ? `Lepas sematan 2FA ${esc(entry.name)}` : `Sematkan 2FA ${esc(entry.name)}`}">${entry.pinned ? ICONS.starFilled : ICONS.star}</button>
                    <button type="button" class="card-action-btn" data-totp-edit="${esc(entry.id)}" title="Edit nama &amp; secret 2FA" aria-label="Edit 2FA ${esc(entry.name)}">${ICONS.edit}</button>
                    <button type="button" class="card-action-btn danger" data-totp-delete="${esc(entry.id)}" title="Hapus akun 2FA" aria-label="Hapus 2FA ${esc(entry.name)}">${ICONS.trash}</button>
                  </div>
                </div>
                <div class="auth2fa-code-row">
                  <button type="button" class="auth2fa-code-btn ${expiring ? "is-expiring" : ""}" data-totp-copy="${esc(entry.id)}" aria-label="Salin kode 2FA untuk ${esc(entry.name)}" title="Klik untuk menyalin kode 6 digit">
                    <span data-totp-code-text="${esc(entry.id)}">${esc(codeDisplay)}</span>
                    <span class="auth2fa-copy-icon" aria-hidden="true">${ICONS.copy}</span>
                  </button>
                  <div class="auth2fa-ring-wrap ${expiring ? "is-expiring" : ""}" data-totp-ring-wrap="1" title="Kode berganti setiap 30 detik">
                    <svg class="auth2fa-ring-svg" viewBox="0 0 36 36" aria-hidden="true">
                      <circle class="auth2fa-ring-track" cx="18" cy="18" r="14"></circle>
                      <circle class="auth2fa-ring-progress" data-totp-ring-progress="1" cx="18" cy="18" r="14" stroke-dasharray="${circ}" stroke-dashoffset="${offset}"></circle>
                    </svg>
                    <span class="auth2fa-ring-text" data-totp-rem-text="1">${rem}s</span>
                  </div>
                </div>
              </article>
            `;
          })
          .join("")}
      </div>
    `;
  }

  el.auth2faView.innerHTML = `
    <div class="auth2fa-header">
      <div>
        <h2>2FA Authenticator</h2>
        <p>Generate kode TOTP 6 digit otomatis setiap 30 detik (seperti Google Authenticator)</p>
      </div>
      <div class="auth2fa-header-actions">
        <button type="button" class="btn-secondary" id="btnImportTotpCreds">Import dari Profil</button>
        <button type="button" class="btn-primary" id="btnAddTotp">${ICONS.plus}<span>Tambah 2FA</span></button>
      </div>
    </div>

    <div class="auth2fa-quick-bar">
      <label class="auth2fa-quick-label" for="totpQuickSecret">Cek Kode Cepat (tempel Secret 2FA / otpauth:// / email|pass|2fa)</label>
      <div class="auth2fa-quick-controls">
        <input
          id="totpQuickSecret"
          class="auth2fa-quick-input"
          type="text"
          value="${esc(state.totpQuickInput)}"
          placeholder="Contoh: JBSWY3DPEHPK3PXP atau otpauth://totp/... atau email|pass|2fa"
          autocomplete="off"
          spellcheck="false"
        />
      </div>
      <div id="totpQuickResult" class="auth2fa-quick-result hidden" aria-live="polite"></div>
    </div>

    ${listHtml}
  `;

  renderTotpQuickResultHtml();
  if (prevQuickFocused) {
    const inp = el.auth2faView.querySelector("#totpQuickSecret");
    if (inp) {
      inp.focus();
      if (typeof prevSelStart === "number") {
        inp.setSelectionRange(prevSelStart, prevSelStart);
      }
    }
  }
}

function openTotpModal(entryId = null, prefill = null) {
  const existing = entryId ? (state.totpEntries || []).find((e) => e.id === entryId) : null;
  const initName = existing ? existing.name : prefill?.name || "";
  const initIssuer = existing ? existing.issuer || "" : prefill?.issuer || "";
  const initSecret = existing ? existing.secret : prefill?.secret || "";
  state.totpModalActive = { entryId: existing?.id || null, preview: null };

  openModal(`
    <div class="modal-header">
      <h2>${existing ? "Edit Akun 2FA" : "Tambah Akun 2FA"}</h2>
      <button type="button" class="icon-btn-sm" data-close-modal aria-label="Tutup modal">${ICONS.close}</button>
    </div>
    <form id="formTotpEntry">
      <div class="modal-body">
        <div class="form-field">
          <label for="totpNameInput">Nama Akun</label>
          <span id="totpNameHint" class="form-hint">Contoh: Gmail Bisnis, Facebook Ads, GitHub</span>
          <input
            id="totpNameInput"
            name="name"
            type="text"
            value="${esc(initName)}"
            placeholder="Gmail Bisnis"
            aria-describedby="totpNameHint"
            autocomplete="off"
            required
          />
        </div>

        <div class="form-field">
          <label for="totpIssuerInput">Layanan / Label (opsional)</label>
          <span id="totpIssuerHint" class="form-hint">Contoh: Google, Meta, GitHub, Cloudflare</span>
          <input
            id="totpIssuerInput"
            name="issuer"
            type="text"
            value="${esc(initIssuer)}"
            placeholder="Google"
            aria-describedby="totpIssuerHint"
            autocomplete="off"
          />
        </div>

        <div class="form-field">
          <label for="totpSecretInput">Secret Key 2FA / otpauth:// / email|pass|2fa</label>
          <span id="totpSecretHint" class="form-hint">Tempel kode Base32 (spasi/tanda hubung otomatis dibersihkan), URI otpauth://, atau format email|password|2fa.</span>
          <div class="auth2fa-secret-row">
            <input
              id="totpSecretInput"
              name="secret"
              type="password"
              value="${esc(initSecret)}"
              placeholder="JBSWY3DPEHPK3PXP"
              aria-describedby="totpSecretHint"
              autocomplete="off"
              spellcheck="false"
              required
            />
            <button type="button" class="icon-btn" id="btnToggleTotpSecretVis" aria-label="Tampilkan secret 2FA" aria-pressed="false">${ICONS.eye}</button>
          </div>
        </div>

        <div id="totpModalPreview" class="auth2fa-preview-box is-empty" aria-live="polite">
          Masukkan secret 2FA di atas untuk melihat pratinjau kode 6 digit.
        </div>
      </div>
      <div class="modal-footer">
        <button type="button" class="btn-secondary" data-close-modal>Batal</button>
        <button type="submit" class="btn-primary">${existing ? "Simpan Perubahan" : "Simpan 2FA"}</button>
      </div>
    </form>
  `);

  const form = el.modalDialog.querySelector("#formTotpEntry");
  const nameInput = el.modalDialog.querySelector("#totpNameInput");
  const issuerInput = el.modalDialog.querySelector("#totpIssuerInput");
  const secretInput = el.modalDialog.querySelector("#totpSecretInput");
  const toggleBtn = el.modalDialog.querySelector("#btnToggleTotpSecretVis");
  const previewBox = el.modalDialog.querySelector("#totpModalPreview");

  let modalReqSeq = 0;
  const runPreview = async () => {
    const raw = secretInput.value.trim();
    const seq = ++modalReqSeq;
    if (!raw) {
      state.totpModalActive = { entryId: existing?.id || null, preview: null };
      previewBox.className = "auth2fa-preview-box is-empty";
      previewBox.textContent = "Masukkan secret 2FA di atas untuk melihat pratinjau kode 6 digit.";
      return;
    }
    try {
      const res = await invoke("preview_totp_input", { raw });
      if (seq !== modalReqSeq || !el.modalDialog.contains(previewBox)) return;
      state.totpModalActive = { entryId: existing?.id || null, preview: res };
      if (!nameInput.value.trim() && res.suggestedName) {
        nameInput.value = res.suggestedName;
      }
      if (!issuerInput.value.trim() && res.suggestedIssuer) {
        issuerInput.value = res.suggestedIssuer;
      }
      const rem = currentTotpRemaining();
      previewBox.className = "auth2fa-preview-box";
      previewBox.innerHTML = `
        <div style="display:flex;align-items:center;gap:10px;">
          <span class="auth2fa-quick-code" data-totp-modal-code="1">${esc(formatTotpSix(res.code))}</span>
          <span class="auth2fa-quick-meta" data-totp-modal-rem="1">${rem}s</span>
        </div>
        <button type="button" class="mini-pill-btn gray" id="btnTotpModalCopy">Salin</button>
      `;
      previewBox.querySelector("#btnTotpModalCopy")?.addEventListener("click", async () => {
        if (await copyTextToClipboard(res.code)) {
          showToast(`Kode 2FA disalin: ${formatTotpSix(res.code)}`, "success");
        }
      });
    } catch (err) {
      if (seq !== modalReqSeq || !el.modalDialog.contains(previewBox)) return;
      state.totpModalActive = { entryId: existing?.id || null, preview: null };
      previewBox.className = "auth2fa-preview-box is-error";
      previewBox.textContent = String(err || "Secret 2FA tidak valid");
    }
  };

  toggleBtn?.addEventListener("click", () => {
    const showing = secretInput.type === "text";
    secretInput.type = showing ? "password" : "text";
    toggleBtn.innerHTML = showing ? ICONS.eye : ICONS.eyeOff;
    toggleBtn.setAttribute("aria-pressed", showing ? "false" : "true");
    toggleBtn.setAttribute("aria-label", showing ? "Tampilkan secret 2FA" : "Sembunyikan secret 2FA");
  });

  secretInput.addEventListener("input", runPreview);
  if (initSecret) {
    runPreview();
  }

  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    try {
      const updated = await invoke("save_totp_entry", {
        id: existing ? existing.id : null,
        name: nameInput.value.trim(),
        issuer: issuerInput.value.trim(),
        secret: secretInput.value.trim(),
        pinned: existing ? Boolean(existing.pinned) : false,
      });
      state.totpEntries = updated || [];
      closeModal();
      renderSidebarCountsAndGroups();
      if (state.activeFilter === "authenticator") {
        await refreshTotpCodes();
        renderAuth2faView();
      }
      showToast(existing ? "Akun 2FA diperbarui" : "Akun 2FA ditambahkan", "success");
    } catch (err) {
      showToast(String(err), "error");
    }
  });
}

function openDeleteTotpConfirmModal(entry) {
  openModal(`
    <div class="modal-header">
      <h2>Hapus Akun 2FA?</h2>
      <button type="button" class="icon-btn-sm" data-close-modal aria-label="Tutup modal">${ICONS.close}</button>
    </div>
    <div class="modal-body">
      <p style="margin:0;color:var(--text-secondary);font-size:13px;">
        Hapus <strong style="color:var(--text-primary);">${esc(entry.name)}</strong>${entry.issuer ? ` (${esc(entry.issuer)})` : ""} dari 2FA Authenticator? Pastikan Anda masih menyimpan backup secret key-nya.
      </p>
    </div>
    <div class="modal-footer">
      <button type="button" class="btn-secondary" data-close-modal>Batal</button>
      <button type="button" class="btn-danger" id="btnConfirmDeleteTotp">Hapus</button>
    </div>
  `);
  el.modalDialog.querySelector("#btnConfirmDeleteTotp")?.addEventListener("click", async () => {
    try {
      const updated = await invoke("delete_totp_entry", { id: entry.id });
      state.totpEntries = updated || [];
      delete state.totpCodes[entry.id];
      closeModal();
      renderSidebarCountsAndGroups();
      if (state.activeFilter === "authenticator") {
        renderAuth2faView();
      }
      showToast(`Akun 2FA "${entry.name}" dihapus`, "success");
    } catch (err) {
      showToast(String(err), "error");
    }
  });
}

async function pollOtpCepatOrder(orderId, silent = true) {
  const apiKey = (state.otpcepatConfig?.apiKey || "").trim();
  if (!apiKey || !orderId) return;
  try {
    const res = await invoke("otpcepat_check_order", { apiKey, orderId });
    const idx = (state.otpActiveOrders || []).findIndex((o) => o.orderId === orderId);
    if (idx !== -1) {
      const prev = state.otpActiveOrders[idx];
      const next = {
        ...prev,
        status: res.status || prev.status,
        sms: res.sms || prev.sms || "",
        otpCode: res.otpCode || prev.otpCode || "",
        received: Boolean(res.received),
      };
      state.otpActiveOrders[idx] = next;
      if (next.otpCode && !prev.otpCode) {
        showToast(`OTP SMS masuk (${next.number}): ${next.otpCode}`, "success");
      } else if (!silent && !next.otpCode) {
        showToast(`Status order: ${next.status}`, "info");
      }
      renderSidebarCountsAndGroups();
      if (state.activeFilter === "otpcepat") {
        renderOtpCepatView();
      }
    }
  } catch (err) {
    if (!silent) showToast(String(err), "error");
  }
}

function formatOtpCountryLabel(c) {
  if (!c) return "";
  const isIndo = String(c.countryId) === "6" || /wakanda/i.test(c.countryName || "");
  return isIndo
    ? `Indonesia — ${c.countryName} (ID ${c.countryId})`
    : `${c.countryName} (ID ${c.countryId})`;
}

function formatIdrPrice(p) {
  const num = Number(String(p || "").replace(/[^0-9]/g, ""));
  if (!Number.isFinite(num) || num <= 0) return p ? `Rp ${p}` : "Rp 0";
  return `Rp ${num.toLocaleString("id-ID")}`;
}

function renderOtpCepatView() {
  if (!el.otpCepatView) return;
  const cfg = state.otpcepatConfig || {};
  const isPromo = (cfg.serviceTier || "promo") !== "regular";
  const effectiveCountryId = isPromo ? cfg.countryId || "6" : cfg.countryId;
  const effectiveCountryLabel = isPromo
    ? "Indonesia — Wakanda (Indo)"
    : cfg.countryName || effectiveCountryId || "-";
  const ready = Boolean(cfg.apiKey && effectiveCountryId && cfg.serviceId);
  const prof = state.otpCache?.profile;
  const orders = state.otpActiveOrders || [];

  const ordersHtml =
    orders.length === 0
      ? `
        <div class="auth2fa-empty">
          <h3>Belum ada order nomor SMS aktif</h3>
          <p>${
            ready
              ? `Siap memesan nomor ${esc(cfg.serviceName || cfg.serviceId)} (${esc(cfg.countryName || cfg.countryId)}, operator: ${esc(cfg.operatorId || "random")}).`
              : "Atur API Key, Negara, dan Layanan terlebih dahulu di Pengaturan → SMS OTP."
          }</p>
          <div class="auth2fa-empty-actions">
            ${
              ready
                ? `<button type="button" class="btn-primary" id="btnOtpOrderNowEmpty">${ICONS.plus}<span>Order Nomor SMS</span></button>`
                : `<button type="button" class="btn-primary" id="btnOtpOpenSettingsEmpty">${ICONS.settings}<span>Buka Pengaturan SMS OTP</span></button>`
            }
          </div>
        </div>
      `
      : `
        <div class="auth2fa-grid">
          ${orders
            .map((o) => {
              const stLc = String(o.status || "").toLowerCase();
              const isCancel = stLc.includes("cancel");
              const isDone = stLc === "done";
              const pillCls = o.received || isDone ? "received" : isCancel ? "cancelled" : "waiting";
              const cardCls = o.received || isDone ? "is-received" : isCancel ? "is-cancelled" : "";
              const otpDisp = o.otpCode ? formatTotpSix(o.otpCode) : "Menunggu SMS...";
              return `
                <article class="otp-order-card ${cardCls}">
                  <div class="otp-order-head">
                    <button type="button" class="otp-number-btn" data-otp-copy-num="${esc(o.number)}" title="Salin nomor HP">
                      <span>${esc(o.number)}</span>
                      <span class="auth2fa-copy-icon" aria-hidden="true">${ICONS.copy}</span>
                    </button>
                    <span class="otp-status-pill ${pillCls}">${esc(o.status || "Waiting SMS")}</span>
                  </div>
                  <div class="form-hint" style="margin:0;">
                    Layanan: <strong>${esc(o.serviceName || cfg.serviceName || "-")}</strong>${o.price ? ` • Harga: ${esc(o.price)}` : ""}
                  </div>
                  <div class="auth2fa-code-row">
                    <button type="button" class="auth2fa-code-btn" ${o.otpCode ? `data-otp-copy-code="${esc(o.otpCode)}"` : "disabled"} title="${o.otpCode ? "Salin kode OTP SMS" : "Menunggu SMS masuk"}">
                      <span style="font-size:${o.otpCode ? "22px" : "13px"};">${esc(otpDisp)}</span>
                      ${o.otpCode ? `<span class="auth2fa-copy-icon" aria-hidden="true">${ICONS.copy}</span>` : ""}
                    </button>
                  </div>
                  ${o.sms ? `<div class="otp-sms-box">${esc(o.sms)}</div>` : ""}
                  <div class="otp-order-actions">
                    <button type="button" class="mini-pill-btn gray" data-otp-check="${esc(o.orderId)}">Cek</button>
                    ${
                      !isCancel && !isDone
                        ? `
                          <button type="button" class="mini-pill-btn gray" data-otp-set="${esc(o.orderId)}" data-otp-code="3">Resend</button>
                          <button type="button" class="mini-pill-btn green" data-otp-set="${esc(o.orderId)}" data-otp-code="4">Selesai</button>
                          <button type="button" class="mini-pill-btn red" data-otp-set="${esc(o.orderId)}" data-otp-code="2">Cancel / Refund</button>
                        `
                        : `<button type="button" class="mini-pill-btn gray" data-otp-remove="${esc(o.orderId)}">Hapus Kartu</button>`
                    }
                  </div>
                </article>
              `;
            })
            .join("")}
        </div>
      `;

  el.otpCepatView.innerHTML = `
    <div class="auth2fa-header">
      <div>
        <h2>SMS OTP (OTPCepat)</h2>
        <p>Order nomor virtual &amp; terima SMS OTP otomatis. Auto-Login juga otomatis memesan nomor saat Google meminta input HP baru (tidak pernah mengisi 2FA ke kotak SMS).</p>
      </div>
      <div class="auth2fa-header-actions">
        <button type="button" class="btn-secondary" id="btnOtpRefreshBalance">Cek Saldo</button>
        <button type="button" class="btn-secondary" id="btnOtpOpenSettings">${ICONS.settings}<span>Pengaturan API</span></button>
        <button type="button" class="btn-primary" id="btnOtpOrderNow" ${ready ? "" : "disabled"}>${ICONS.plus}<span>Order Nomor</span></button>
      </div>
    </div>

    <div class="auth2fa-quick-bar">
      <div style="display:flex;align-items:center;justify-content:space-between;gap:10px;flex-wrap:wrap;font-size:12.5px;">
        <span>
          Status Auto-SMS: <strong style="color:${cfg.autoEnabled && ready ? "#4ade80" : "#fcd34d"};">${cfg.autoEnabled && ready ? "AKTIF saat Auto-Login" : "Nonaktif / belum lengkap"}</strong>
          • Mode: <strong style="color:${isPromo ? "#6ee7b7" : "#93c5fd"};">${isPromo ? "Harga Promo" : "Prioritas / Reguler"}</strong>
          • Negara: <strong>${esc(effectiveCountryLabel)}</strong>
          ${cfg.serviceName || cfg.serviceId ? ` • Layanan: <strong>${esc(cfg.serviceName || cfg.serviceId)}</strong>` : ""}
          ${cfg.operatorId ? ` • Operator: <strong>${esc(cfg.operatorId)}</strong>` : ""}
        </span>
        <span id="otpBalanceSummary">${prof ? `Saldo: <strong style="color:#4ade80;">${esc(prof.saldo)}</strong> (${esc(prof.email)})` : cfg.apiKey ? "Klik Cek Saldo untuk lihat saldo" : "API Key belum diisi"}</span>
      </div>
    </div>

    ${ordersHtml}
  `;
}

function renderProfiles() {
  if (state.activeFilter === "otpcepat") {
    el.contextBanner.classList.add("hidden");
    el.contextBanner.innerHTML = "";
    if (el.selectionBar) {
      el.selectionBar.classList.add("hidden");
      el.selectionBar.innerHTML = "";
    }
    el.profileContainer.classList.add("hidden");
    el.profileContainer.innerHTML = "";
    el.emptyState.classList.add("hidden");
    if (el.auth2faView) {
      el.auth2faView.classList.add("hidden");
      el.auth2faView.innerHTML = "";
    }
    if (el.otpCepatView) {
      el.otpCepatView.classList.remove("hidden");
      renderOtpCepatView();
    }
    return;
  }

  if (el.otpCepatView) {
    el.otpCepatView.classList.add("hidden");
    el.otpCepatView.innerHTML = "";
  }

  if (state.activeFilter === "authenticator") {
    el.contextBanner.classList.add("hidden");
    el.contextBanner.innerHTML = "";
    if (el.selectionBar) {
      el.selectionBar.classList.add("hidden");
      el.selectionBar.innerHTML = "";
    }
    el.profileContainer.classList.add("hidden");
    el.profileContainer.innerHTML = "";
    el.emptyState.classList.add("hidden");
    if (el.auth2faView) {
      el.auth2faView.classList.remove("hidden");
      renderAuth2faView();
      if (
        currentTotpPeriod() !== state.totpLastPeriod ||
        (state.totpEntries || []).some((e) => !state.totpCodes[e.id])
      ) {
        refreshTotpCodes();
      }
    }
    return;
  }

  if (el.auth2faView) {
    el.auth2faView.classList.add("hidden");
    el.auth2faView.innerHTML = "";
  }
  el.profileContainer.classList.remove("hidden");

  const items = getCombinedItems();
  renderContextBanner(items.length);

  if (items.length === 0) {
    renderSelectionBar([]);
    el.profileContainer.innerHTML = "";
    el.emptyState.classList.remove("hidden");
    if (state.search.trim()) {
      el.emptyState.innerHTML = `
        <h3>Tidak ada profil yang cocok</h3>
        <p>Pencarian "${esc(state.search)}" tidak menemukan hasil.</p>
        <button class="btn-secondary" id="btnResetSearch">Bersihkan Pencarian</button>
      `;
    } else if (state.activeFilter === "custom") {
      el.emptyState.innerHTML = `
        <h3>Belum ada profil custom</h3>
        <p>Tambahkan folder --user-data-dir terpisah untuk meluncurkan profil Chrome portable dari panel ini.</p>
        <button class="btn-primary" id="btnEmptyAddCustom">${ICONS.plus}<span>Tambah Profil Custom</span></button>
      `;
    } else {
      el.emptyState.innerHTML = `
        <h3>Daftar profil kosong</h3>
        <p>Belum ada profil pada kategori ini.</p>
      `;
    }
    return;
  }

  el.emptyState.classList.add("hidden");
  renderSelectionBar(items);
  const isList = state.settings.viewMode === "list";
  el.profileContainer.className = isList ? "profile-list" : "profile-grid";

  if (isList) {
    el.profileContainer.innerHTML = items
      .map((item) => {
        const groupChip = item.group ? `<span class="chip chip-group">${esc(item.group)}</span>` : "";
        const folderChip = `<span class="chip">${esc(item.folderLabel)}</span>`;
        const showSplit = item.kind === "standard" && item.parentAccountCount >= 2;
        const accountsHtml =
          item.accounts.length > 0
            ? item.accounts
                .map((acc, idx) => renderAccountItemHtml(item.directory, item.displayName, acc, idx, showSplit))
                .join("")
            : `<div class="acct-empty">Tidak ada akun Google login</div>`;
        const isOpen = isItemOpen(item);
        const deletable = isItemDeletable(item);
        const selKey = selectionKeyOf(item);
        const isSelected = deletable && state.selectedProfiles.has(selKey);
        const selectControl = deletable
          ? `<label class="item-select-wrap" data-select-wrap="1" title="Pilih profil"><input type="checkbox" class="select-checkbox item-select-checkbox" data-select-key="${esc(selKey)}" aria-label="Pilih ${esc(item.displayName)}" ${isSelected ? "checked" : ""} /></label>`
          : `<span class="item-select-spacer"></span>`;

        return `
          <div class="profile-row ${isOpen ? "is-open" : ""} ${isSelected ? "is-selected" : ""}" style="--card-accent:${esc(item.accentColor)}" data-launch-kind="${item.kind}" data-launch-dir="${esc(item.directory)}" data-launch-slot="${item.splitAccount ? esc(item.targetAuthuser ?? "") : ""}" data-launch-email="${item.splitAccount ? esc(item.targetEmail) : ""}">
            ${selectControl}
            ${renderAvatarHtml(item)}
            <div class="card-titles">
              <div class="row-name-line">
                <div class="card-name ${agNameClass(item.agStatus)}">${esc(item.displayName)}</div>
                ${renderOpenBadgeHtml(isOpen)}
              </div>
              <div style="margin-top:3px;">${renderBadgeStripHtml(item)}</div>
            </div>
            <div class="row-accounts">${accountsHtml}</div>
            <div class="chip-row">${groupChip}${folderChip}</div>
            ${renderActionsHtml(item)}
          </div>
        `;
      })
      .join("");
  } else {
    el.profileContainer.innerHTML = items
      .map((item) => {
        const groupChip = item.group ? `<span class="chip chip-group">${esc(item.group)}</span>` : "";
        const folderChip = `<span class="chip">${esc(item.folderLabel)}</span>`;
        const noteHtml = item.note ? `<div class="card-note">${esc(item.note)}</div>` : "";
        const isOpen = isItemOpen(item);
        const deletable = isItemDeletable(item);
        const selKey = selectionKeyOf(item);
        const isSelected = deletable && state.selectedProfiles.has(selKey);
        const selectControl = deletable
          ? `<label class="item-select-wrap" data-select-wrap="1" title="Pilih profil"><input type="checkbox" class="select-checkbox item-select-checkbox" data-select-key="${esc(selKey)}" aria-label="Pilih ${esc(item.displayName)}" ${isSelected ? "checked" : ""} /></label>`
          : "";

        return `
          <div class="profile-card ${isOpen ? "is-open" : ""} ${isSelected ? "is-selected" : ""}" style="--card-accent:${esc(item.accentColor)}" data-launch-kind="${item.kind}" data-launch-dir="${esc(item.directory)}" data-launch-slot="${item.splitAccount ? esc(item.targetAuthuser ?? "") : ""}" data-launch-email="${item.splitAccount ? esc(item.targetEmail) : ""}">
            <div class="card-head">
              ${selectControl}
              ${renderAvatarHtml(item)}
              <div class="card-titles">
                <div class="card-name ${agNameClass(item.agStatus)}">${esc(item.displayName)}</div>
                <div class="card-sub">${esc(item.subtext)}</div>
              </div>
              ${renderOpenBadgeHtml(isOpen)}
            </div>
            ${renderBadgeStripHtml(item)}
            ${renderAccountsBoxHtml(item, 3)}
            ${noteHtml}
            <div class="card-footer">
              <div class="chip-row">${groupChip}${folderChip}</div>
              ${renderActionsHtml(item)}
            </div>
          </div>
        `;
      })
      .join("");
  }
}

async function handleProxyExtensionConflicts(kind, directory, label, conflicts) {
  if (!Array.isArray(conflicts) || conflicts.length === 0) return;
  if (kind === "custom") {
    showToast(
      `Ekstensi proxy aktif di ${label}: ${conflicts.join(", ")} — matikan di chrome://extensions agar IP proxy ChromeBox tidak tertimpa`,
      "error"
    );
    return;
  }

  const list = conflicts.map((c) => `• ${c}`).join("\n");
  const openExt = window.confirm(
    `Perhatian: Profil "${label}" memiliki ekstensi proxy/VPN yang masih aktif:\n\n${list}\n\n` +
      `Di Chrome, ekstensi ini menimpa proxy ChromeBox sehingga IP tidak akan berubah.\n\n` +
      `Klik OK untuk langsung membuka halaman chrome://extensions di profil ini agar Anda bisa mematikannya.`
  );
  if (openExt) {
    try {
      await invoke("open_chrome_extensions_page", { directory });
      showToast("Membuka chrome://extensions — matikan ekstensi proxy lalu refresh cek IP", "info");
    } catch (extErr) {
      showToast(String(extErr), "error");
    }
  }
}

async function launchItem(kind, directory, incognito = false, splitSlot = "", splitEmail = "") {
  let urlOverride = null;
  if (kind !== "custom" && splitSlot !== "" && Number(splitSlot) > 0) {
    urlOverride = `https://www.google.com/?authuser=${encodeURIComponent(splitSlot)}`;
  }
  const stdTarget = kind === "custom" ? null : state.profiles.find((p) => p.directory === directory);
  const customTarget = kind === "custom" ? state.customProfiles.find((p) => p.id === directory) : null;
  const label =
    kind === "custom"
      ? customTarget?.name || "Profil Custom"
      : splitEmail || stdTarget?.alias || stdTarget?.name || directory;

  try {
    const res =
      kind === "custom"
        ? await invoke("launch_custom_profile", { id: directory, incognito, urlOverride: null })
        : await invoke("launch_chrome_profile", { directory, incognito, urlOverride });

    const launchAction = typeof res === "string" ? res : res?.action || "launched";
    const proxyConflicts = Array.isArray(res?.proxyConflicts) ? res.proxyConflicts : [];

    if (launchAction === "focused") {
      showToast(`Fokus ke ${label} (sudah terbuka)`, "info");
      refreshOpenProfiles();
      await handleProxyExtensionConflicts(kind, directory, label, proxyConflicts);
      return;
    }

    showToast(`Membuka ${label}${incognito ? " (Incognito)" : ""}...`, "success");

    if (state.settings.minimizeOnLaunch) {
      try {
        await getCurrentWindow().minimize();
      } catch {
        // Ignore
      }
    }

    await loadDashboard(false);
    setTimeout(() => refreshOpenProfiles(), 1000);
    setTimeout(() => refreshOpenProfiles(), 2500);
    await handleProxyExtensionConflicts(kind, directory, label, proxyConflicts);
  } catch (err) {
    const msg = String(err);
    if (kind !== "custom" && msg.includes("PROFILE_LOCKED_IN_CHROME::")) {
      const ok = window.confirm(
        `Profil "${directory}" masih aktif di memori/background Chrome (tanpa proxy) sehingga Chrome mengabaikan setting proxy baru.\n\n` +
          `Klik OK untuk menutup background Chrome secara aman lalu langsung membuka profil ini dengan IP Proxy (semua akun Google tetap login).`
      );
      if (ok) {
        try {
          showToast("Menutup background Chrome & membuka profil dengan Proxy...", "info");
          const restartRes = await invoke("restart_chrome_and_launch_profile", {
            directory,
            incognito,
            urlOverride,
          });
          const restartConflicts = Array.isArray(restartRes?.proxyConflicts)
            ? restartRes.proxyConflicts
            : [];
          showToast(`Membuka ${directory} dengan IP Proxy aktif!`, "success");
          await loadDashboard(false);
          setTimeout(() => refreshOpenProfiles(), 1000);
          setTimeout(() => refreshOpenProfiles(), 2500);
          await handleProxyExtensionConflicts(kind, directory, label, restartConflicts);
        } catch (restartErr) {
          showToast(String(restartErr), "error");
        }
      } else {
        showToast("Dibatalkan — tutup Chrome (termasuk background) dulu agar IP proxy aktif.", "info");
      }
      return;
    }
    showToast(msg, "error");
  }
}

async function startScanTargets(targets, concurrency, autoAppeal = null) {
  if (!targets || targets.length === 0) {
    showToast("Tidak ada akun login yang bisa dipindai pada pilihan ini", "error");
    return;
  }
  const appealFlag =
    autoAppeal !== null ? Boolean(autoAppeal) : state.settings.autoSubmitAppeal !== false;
  try {
    const snap = await invoke("start_ag_scan", {
      targets,
      concurrency,
      autoAppeal: appealFlag,
    });
    state.scanner = snap;
    renderScanBar();
    showToast(
      `Memulai scan ${targets.length} akun (${snap.concurrency} paralel${appealFlag ? " + Auto Appeal" : ""})...`,
      "success"
    );
  } catch (err) {
    showToast(String(err), "error");
  }
}

async function cycleAgStatusManual(directory, email, current) {
  const next = current === "active" ? "suspended" : current === "suspended" ? "" : "active";
  try {
    await invoke("set_ag_status_manual", { directory, email: email || "", status: next });
    const label = next === "active" ? "AG Aktif (Hijau)" : next === "suspended" ? "AG Suspend (Merah)" : "Status AG direset";
    showToast(label, "success");
    await loadDashboard(false);
  } catch (err) {
    showToast(String(err), "error");
  }
}

async function togglePin(kind, id) {
  try {
    if (kind === "custom") {
      const found = state.customProfiles.find((p) => p.id === id);
      if (!found) return;
      await invoke("save_custom_profile", {
        profile: { ...found, pinned: !found.pinned },
      });
    } else {
      await invoke("toggle_pin_profile", { directory: id });
    }
    await loadDashboard(false);
  } catch (err) {
    showToast(String(err), "error");
  }
}

async function openFolder(kind, id) {
  try {
    if (kind === "custom") {
      const found = state.customProfiles.find((p) => p.id === id);
      if (!found) return;
      await invoke("open_profile_folder", { target: found.userDataDir, isCustom: true });
    } else {
      await invoke("open_profile_folder", { target: id, isCustom: false });
    }
  } catch (err) {
    showToast(String(err), "error");
  }
}

/* Modals */
function openModal(html) {
  el.modalDialog.classList.remove("modal-dialog-wide");
  el.modalDialog.innerHTML = html;
  el.modalBackdrop.classList.remove("hidden");
  const firstInput = el.modalDialog.querySelector("input, textarea, select");
  if (firstInput) firstInput.focus();
}

function closeModal() {
  state.totpModalActive = null;
  el.modalBackdrop.classList.add("hidden");
  el.modalDialog.classList.remove("modal-dialog-wide");
  el.modalDialog.innerHTML = "";
}

function openForwarderModal(kind, id, sourceEmail = "", authuser = 0) {
  const stdProf = kind === "standard" ? state.profiles.find((p) => p.directory === id) : null;
  const customProf = kind === "custom" ? state.customProfiles.find((p) => p.id === id) : null;
  const displayName = stdProf ? stdProf.alias || stdProf.name : customProf?.name || id;
  const effectiveSource =
    String(sourceEmail || "").trim() ||
    stdProf?.accounts?.[0]?.email ||
    stdProf?.email ||
    customProf?.email ||
    "";
  const slotNum = Number(authuser) || 0;
  const existingFwd = getAccountForwarder(id, effectiveSource);
  const savedCredPipe = getSavedCredentialPipe(id, effectiveSource);
  const defaultTarget =
    existingFwd?.targetEmail || state.mailApiConfig?.defaultTargetEmail || "";
  let createdShareToken = existingFwd?.shareToken || "";

  openModal(`
    <div class="modal-header">
      <h2>Auto-Forwarder Gmail: ${esc(displayName)}</h2>
      <button class="icon-btn-sm" data-close-modal>${ICONS.close}</button>
    </div>
    <form id="formForwarder">
      <div class="modal-body">
        <div class="form-field">
          <label>Akun Gmail Sumber</label>
          <input type="text" value="${esc(effectiveSource || `${id} (/u/${slotNum})`)} ${effectiveSource ? `(/u/${slotNum})` : ""}" disabled />
          <span class="form-hint">Profil: ${esc(id)} • API Mail: ${esc(state.mailApiConfig?.baseUrl || "https://mail.devcurl.me")}</span>
        </div>

        <div class="form-field">
          <div style="display:flex;justify-content:space-between;align-items:center;gap:8px;flex-wrap:wrap;">
            <label style="margin:0;">Email Tujuan Forward</label>
            <div style="display:flex;gap:6px;">
              <button type="button" class="mini-pill-btn gray" id="btnFwdGenerateInbox">Generate Inbox</button>
              <button type="button" class="mini-pill-btn green" id="btnFwdCheckInbox">Cek OTP / Link</button>
            </div>
          </div>
          <input
            type="email"
            id="fwdTargetEmail"
            name="targetEmail"
            required
            value="${esc(defaultTarget)}"
            placeholder="Contoh: ryandiaz@dropdeck.biz.id"
          />
          <span class="form-hint">OTP &amp; link konfirmasi Gmail diambil otomatis dari <code>${esc(state.mailApiConfig?.baseUrl || "https://mail.devcurl.me")}</code>.</span>
        </div>

        <div id="fwdInboxResultBox" class="fwd-inbox-box hidden"></div>

        <div class="form-field">
          <label>Kredensial Akun Sumber (<code>email|password|2fa</code>) — Opsional</label>
          <input
            type="text"
            id="fwdCredentialInput"
            name="rawCredential"
            autocomplete="off"
            spellcheck="false"
            value="${esc(savedCredPipe)}"
            placeholder="Kosongkan jika tidak perlu, atau isi: email@gmail.com|password|SECRET2FA"
          />
          <span class="form-hint" style="${savedCredPipe ? "color:#4ade80;" : ""}">
            ${
              savedCredPipe
                ? "Kredensial sudah tersimpan lokal — otomatis ditampilkan untuk auto re-auth Google."
                : "Opsional: jika diisi, ChromeBox otomatis melewati layar verifikasi Password / 2FA TOTP Gmail. Jika dikosongkan, Anda bisa verifikasi manual di Chrome."
            }
          </span>
        </div>

        <label class="checkbox-row">
          <input type="checkbox" id="fwdSaveCredChk" checked />
          <span>Simpan <code>email|password|2fa</code> secara lokal untuk profil ini</span>
        </label>

        <div style="display:flex;justify-content:space-between;align-items:center;font-size:12px;color:#94a3b8;">
          <span>${state.mailApiConfig?.apiKey ? "Admin API Key mail.devcurl.me aktif" : "Mode publik (tanpa Admin API Key — cukup untuk cek OTP & buat inbox 24 jam)"}</span>
          <button type="button" class="mini-pill-btn gray" id="btnFwdOpenMailSettings">Atur Mail API</button>
        </div>
      </div>
      <div class="modal-footer modal-footer-split">
        <button type="button" class="btn-secondary" id="btnFwdSaveOnly">Simpan Data Saja</button>
        <div style="display:flex;gap:8px;">
          <button type="button" class="btn-secondary" data-close-modal>Batal</button>
          <button type="submit" class="btn-primary">${ICONS.forward}<span>Mulai Auto Forwarder</span></button>
        </div>
      </div>
    </form>
  `);

  const targetInput = document.getElementById("fwdTargetEmail");
  const credInput = document.getElementById("fwdCredentialInput");
  const saveCredChk = document.getElementById("fwdSaveCredChk");
  const inboxBox = document.getElementById("fwdInboxResultBox");

  document.getElementById("btnFwdOpenMailSettings")?.addEventListener("click", () => {
    openSettingsModal("mail");
  });

  document.getElementById("btnFwdGenerateInbox")?.addEventListener("click", async () => {
    const btn = document.getElementById("btnFwdGenerateInbox");
    btn.disabled = true;
    const prev = btn.textContent;
    btn.textContent = "Membuat...";
    try {
      const makePermanent = Boolean(state.mailApiConfig?.apiKey);
      const created = await invoke("mail_create_inbox_cmd", {
        username: null,
        domain: null,
        makePermanent,
      });
      if (targetInput) targetInput.value = created.address;
      createdShareToken = created.shareToken || "";
      inboxBox.classList.remove("hidden");
      inboxBox.innerHTML = `<div><strong>Inbox baru dibuat:</strong> <code>${esc(created.address)}</code>${
        created.shareToken ? ' <span class="fwd-otp-chip">Permanen</span>' : " (aktif 24 jam)"
      }</div>`;
      showToast(`Inbox dibuat: ${created.address}`, "success");
    } catch (err) {
      showToast(String(err), "error");
    } finally {
      btn.disabled = false;
      btn.textContent = prev;
    }
  });

  const renderInboxCheck = (res) => {
    const confirm = res?.gmailConfirm;
    const otp = confirm?.code || res?.latestOtp || "";
    const link = confirm?.link || res?.latestLink || "";
    inboxBox.classList.remove("hidden");
    if (!otp && !link) {
      inboxBox.innerHTML = `<div><strong>${esc(res.address)}</strong> — ${res.count} pesan ditemukan, belum ada OTP / link konfirmasi Gmail.</div>`;
      return;
    }
    inboxBox.innerHTML = `
      <div class="fwd-inbox-head">
        <strong>${confirm ? "Konfirmasi Forwarding Gmail Ditemukan" : "OTP / Link Terbaru Ditemukan"}</strong>
        <span style="color:#94a3b8;font-size:11px;">${esc(confirm?.from || res.address)}</span>
      </div>
      <div style="display:flex;gap:8px;flex-wrap:wrap;margin-top:6px;">
        ${
          otp
            ? `<button type="button" class="mini-pill-btn green" data-modal-copy-otp="${esc(otp)}">Salin OTP: ${esc(otp)}</button>`
            : ""
        }
        ${
          link
            ? `<button type="button" class="mini-pill-btn gray" data-modal-open-link="${esc(link)}">Buka Link Verifikasi</button>`
            : ""
        }
      </div>
    `;
  };

  inboxBox?.addEventListener("click", async (e) => {
    const copyBtn = e.target.closest("[data-modal-copy-otp]");
    if (copyBtn) {
      const code = copyBtn.getAttribute("data-modal-copy-otp") || "";
      if (await copyTextToClipboard(code)) {
        showToast(`OTP disalin: ${code}`, "success");
      }
      return;
    }
    const openBtn = e.target.closest("[data-modal-open-link]");
    if (openBtn) {
      const url = openBtn.getAttribute("data-modal-open-link") || "";
      try {
        await invoke("open_external_url", { url });
      } catch (err) {
        showToast(String(err), "error");
      }
    }
  });

  document.getElementById("btnFwdCheckInbox")?.addEventListener("click", async () => {
    const addr = (targetInput?.value || "").trim();
    if (!addr || !addr.includes("@")) {
      showToast("Masukkan email tujuan terlebih dahulu", "error");
      return;
    }
    const btn = document.getElementById("btnFwdCheckInbox");
    btn.disabled = true;
    const prev = btn.textContent;
    btn.textContent = "Mengecek...";
    try {
      const res = await invoke("mail_check_inbox_cmd", { address: addr });
      renderInboxCheck(res);
    } catch (err) {
      inboxBox.classList.remove("hidden");
      inboxBox.innerHTML = `<div style="color:#fca5a5;">Gagal mengecek inbox: ${esc(err)}</div>`;
    } finally {
      btn.disabled = false;
      btn.textContent = prev;
    }
  });

  document.getElementById("btnFwdSaveOnly")?.addEventListener("click", async () => {
    const targetEmail = (targetInput?.value || "").trim();
    const rawCredential = (credInput?.value || "").trim();
    try {
      if (rawCredential && saveCredChk?.checked) {
        await invoke("save_account_credential", {
          directory: id,
          email: effectiveSource,
          rawCredential,
        });
      }
      if (targetEmail) {
        await invoke("save_forwarder_manual", {
          directory: id,
          sourceEmail: effectiveSource,
          targetEmail,
          status: existingFwd?.status || "pending_confirm",
        });
      }
      showToast("Data forwarder & kredensial disimpan lokal", "success");
      await loadDashboard(false);
    } catch (err) {
      showToast(String(err), "error");
    }
  });

  document.getElementById("formForwarder").addEventListener("submit", async (e) => {
    e.preventDefault();
    const targetEmail = (targetInput?.value || "").trim();
    const rawCredential = (credInput?.value || "").trim();
    const saveCredential = Boolean(saveCredChk?.checked);
    try {
      const snap = await invoke("start_gmail_forwarder", {
        kind,
        id,
        sourceEmail: effectiveSource,
        authuser: slotNum,
        targetEmail,
        rawCredential,
        saveCredential,
        shareToken: createdShareToken || null,
      });
      closeModal();
      if (snap) {
        const list = (state.forwarderJobs || []).filter((j) => j.jobId !== snap.jobId);
        list.push(snap);
        state.forwarderJobs = list;
        renderForwarderBar();
      }
      showToast(`Auto-Forwarder dijalankan ke ${targetEmail}`, "success");
      await loadDashboard(false);
    } catch (err) {
      showToast(String(err), "error");
    }
  });
}

function openScanModal() {
  const visibleTargets = collectTargetsFromItems(getCombinedItems(), false);
  const { standardItems, customItems } = buildDisplayItems();
  const allItems = [...standardItems, ...customItems];
  const allUnchecked = collectTargetsFromItems(allItems, true);
  const allLoggedIn = collectTargetsFromItems(allItems, false);
  const threads = state.settings.scanThreads || 3;
  const autoAppeal = state.settings.autoSubmitAppeal !== false;

  openModal(`
    <div class="modal-header">
      <h2>Scan Status Antigravity (Otomatis Tanpa Ekstensi)</h2>
      <button class="icon-btn-sm" data-close-modal>${ICONS.close}</button>
    </div>
    <form id="formStartScan">
      <div class="modal-body">
        <div class="form-field">
          <label>Cakupan Scan</label>
          <select id="scanScopeSelect" class="select-control" style="width:100%;height:36px;">
            <option value="unchecked">Semua akun Login belum dicek (${allUnchecked.length} akun)</option>
            <option value="visible">Akun Login yang tampil di layar sekarang (${visibleTargets.length} akun)</option>
            <option value="all">Semua akun Login aktif (${allLoggedIn.length} akun)</option>
          </select>
          <span class="form-hint">Profil Logout &amp; Paused otomatis dilewati (tidak diperiksa).</span>
        </div>

        <div class="form-field">
          <label>Jumlah Thread Paralel Sekaligus (Default: 3)</label>
          <select id="scanThreadsSelect" class="select-control" style="width:100%;height:36px;">
            <option value="1" ${threads === 1 ? "selected" : ""}>1 thread (paling ringan)</option>
            <option value="2" ${threads === 2 ? "selected" : ""}>2 threads</option>
            <option value="3" ${threads === 3 ? "selected" : ""}>3 threads (disarankan)</option>
            <option value="4" ${threads === 4 ? "selected" : ""}>4 threads</option>
            <option value="5" ${threads === 5 ? "selected" : ""}>5 threads (cepat)</option>
          </select>
          <span class="form-hint">Langsung jalan otomatis di semua profil Chrome tanpa perlu pasang ekstensi. Profil yang sudah terbuka hanya menutup tab appeal; profil baru otomatis menutup jendelanya.</span>
        </div>

        <label class="checkbox-row">
          <input type="checkbox" id="scanAutoAppeal" ${autoAppeal ? "checked" : ""} />
          <span>Otomatis centang persetujuan ToS &amp; klik Submit Appeal saat akun suspend</span>
        </label>
      </div>
      <div class="modal-footer">
        <button type="button" class="btn-secondary" data-close-modal>Batal</button>
        <button type="submit" class="btn-primary">${ICONS.radar}<span>Mulai Scan</span></button>
      </div>
    </form>
  `);

  document.getElementById("formStartScan").addEventListener("submit", async (e) => {
    e.preventDefault();
    const scope = document.getElementById("scanScopeSelect").value;
    const concurrency = Number(document.getElementById("scanThreadsSelect").value) || 3;
    const autoSubmitAppeal = document.getElementById("scanAutoAppeal").checked;
    await persistSettingsPatch({ scanThreads: concurrency, autoSubmitAppeal });

    const targets =
      scope === "visible" ? visibleTargets : scope === "all" ? allLoggedIn : allUnchecked;

    closeModal();
    await startScanTargets(targets, concurrency, autoSubmitAppeal);
  });
}

function openEditStandardModal(directory, splitEmail = "") {
  const p = state.profiles.find((item) => item.directory === directory);
  if (!p) return;

  const groupOptions = state.groups.map((g) => `<option value="${esc(g)}"></option>`).join("");
  const accounts = p.accounts || [];
  const primaryEmail = accounts[0] ? accounts[0].email : p.email || "";
  const cleanSplitEmail = String(splitEmail || "").trim();
  const targetAgEmail = cleanSplitEmail || primaryEmail;
  const isSecondarySplit = Boolean(
    cleanSplitEmail && (!primaryEmail || cleanSplitEmail.toLowerCase() !== primaryEmail.toLowerCase())
  );
  const splitAcc = isSecondarySplit
    ? accounts.find((a) => (a.email || "").toLowerCase() === cleanSplitEmail.toLowerCase())
    : null;
  const splitAutoPlan = splitAcc?.hostedDomain ? "Workspace" : "Free";
  const planFieldLabel = isSecondarySplit
    ? `Plan Google Akun: ${esc(cleanSplitEmail)} (kosongkan = otomatis)`
    : "Plan Google (kosongkan = deteksi otomatis Chrome)";
  const planFieldValue = isSecondarySplit
    ? getAccountPlanOverride(directory, cleanSplitEmail)
    : p.planOverride || "";
  const planFieldPlaceholder = isSecondarySplit
    ? `Otomatis: ${splitAutoPlan}`
    : `Otomatis: ${p.detectedPlan || "Tidak ada"}`;
  const planFieldHint = isSecondarySplit
    ? `Otomatis: ${esc(splitAutoPlan)}. Chrome hanya menyimpan AI Tier otomatis untuk akun utama Chrome Sync; untuk akun sekunder (/u/1+), atur plan secara manual di sini.`
    : `Deteksi otomatis Chrome: ${esc(p.detectedPlan || "Logout / Tidak ada")} (AI Tier: ${p.aiSubscriptionTier || 0}). Chrome hanya mengisi AI Tier otomatis jika profil login Chrome Sync (bukan login Gmail web saja).`;

  const accountsPreview =
    accounts.length > 0
      ? `<div class="accounts-box">${accounts
          .map((acc, idx) => renderAccountItemHtml(p.directory, p.name, acc, idx, accounts.length >= 2))
          .join("")}</div>`
      : `<div class="accounts-box"><div class="acct-empty">Tidak ada akun Google login</div></div>`;

  openModal(`
    <div class="modal-header">
      <h2>Edit Profil: ${esc(p.name)}</h2>
      <button class="icon-btn-sm" data-close-modal>${ICONS.close}</button>
    </div>
    <form id="formEditStandard">
      <div class="modal-body">
        <div class="form-field">
          <label>Akun Google di Profil Ini (${accounts.length})</label>
          ${accountsPreview}
        </div>
        <div class="form-field">
          <label>Status Antigravity Cepat (${esc(targetAgEmail || p.directory)})</label>
          <div class="ag-quick-row">
            <button type="button" class="mini-pill-btn green" data-modal-ag="active">Set AG Aktif (Hijau)</button>
            <button type="button" class="mini-pill-btn red" data-modal-ag="suspended">Set AG Suspend (Merah)</button>
            <button type="button" class="mini-pill-btn gray" data-modal-ag="">Reset Status</button>
          </div>
        </div>
        <div class="form-field">
          <label>${planFieldLabel}</label>
          <input type="text" name="planOverride" list="planPresets" value="${esc(planFieldValue)}" placeholder="${esc(planFieldPlaceholder)}" />
          <datalist id="planPresets">
            <option value="AI Ultra"></option>
            <option value="AI Pro"></option>
            <option value="AI Plus"></option>
            <option value="Google One"></option>
            <option value="Workspace"></option>
            <option value="Student Pro"></option>
            <option value="Free"></option>
          </datalist>
          <span class="form-hint">${planFieldHint}</span>
        </div>
        <div class="form-field">
          <label>Alias / Nama di Panel (opsional)</label>
          <input type="text" name="alias" value="${esc(p.alias)}" placeholder="${esc(p.name)}" />
          <span class="form-hint">Folder Chrome: ${esc(p.directory)}</span>
        </div>
        <div class="form-field">
          <label>Grup / Tag</label>
          <input type="text" name="group" list="groupDatalist" value="${esc(p.group)}" placeholder="Contoh: Kerja, Pribadi, Klien A" />
          <datalist id="groupDatalist">${groupOptions}</datalist>
        </div>
        <div class="form-field">
          <label>Catatan Singkat</label>
          <input type="text" name="note" value="${esc(p.note)}" placeholder="Contoh: Akun iklan, Dashboard toko..." />
        </div>
        <div class="form-field">
          <label>URL Otomatis Saat Dibuka (opsional)</label>
          <input type="text" name="startupUrl" value="${esc(p.startupUrl)}" placeholder="https://..." />
        </div>
        <div class="form-field">
          <label>Argumen CLI Chrome Tambahan (opsional)</label>
          <input type="text" name="extraArgs" value="${esc(p.extraArgs)}" placeholder='--lang=id' />
        </div>
        <div class="proxy-inline-card">
          <div class="proxy-inline-head">
            <label class="checkbox-row" style="margin:0;">
              <input type="checkbox" name="proxyEnabled" id="stdProxyEnabled" ${p.proxyEnabled ? "checked" : ""} />
              <span>Aktifkan Proxy Profil Ini</span>
            </label>
            <div style="display:flex;gap:6px;">
              <button type="button" class="mini-pill-btn gray" id="btnStdPickPoolProxy">Ambil / Generate</button>
              <button type="button" class="mini-pill-btn green" id="btnStdTestProxy">Tes Proxy</button>
            </div>
          </div>
          <div class="form-field" style="margin-top:8px;">
            <input type="text" name="proxyRaw" id="stdProxyRaw" value="${esc(p.proxyRaw || "")}" placeholder="Kosongkan = pakai pool, atau host:port:user:pass / socks5://..." />
            <span class="form-hint" id="stdProxyTestResult">${p.proxyRaw ? `Preview: ${esc(maskProxyPreview(p.proxyRaw))}` : "Mendukung host:port:user:pass, user:pass@host:port, http://, socks5://"}</span>
          </div>
        </div>
        <label class="checkbox-row">
          <input type="checkbox" name="pinned" ${p.pinned ? "checked" : ""} />
          <span>Sematkan di Favorit (selalu tampil paling atas)</span>
        </label>
      </div>
      <div class="modal-footer modal-footer-split">
        <div style="display:flex;gap:8px;flex-wrap:wrap;">
          <button type="button" class="btn-secondary" id="btnModalOpenFolder">${ICONS.folder}<span>Buka Folder</span></button>
          ${
            p.directory.toLowerCase() !== "default"
              ? `<button type="button" class="btn-danger" id="btnModalDeleteProfile">${ICONS.trash}<span>Hapus Profil</span></button>`
              : ""
          }
        </div>
        <div style="display:flex;gap:8px;">
          <button type="button" class="btn-secondary" data-close-modal>Batal</button>
          <button type="submit" class="btn-primary">Simpan</button>
        </div>
      </div>
    </form>
  `);

  document.getElementById("btnModalOpenFolder").addEventListener("click", () => {
    openFolder("standard", directory);
  });

  document.getElementById("btnModalDeleteProfile")?.addEventListener("click", () => {
    openDeleteProfileConfirmModal(directory);
  });

  bindProfileProxyTestButtons("stdProxyEnabled", "stdProxyRaw", "stdProxyTestResult", "btnStdPickPoolProxy", "btnStdTestProxy");

  el.modalDialog.querySelectorAll("[data-modal-ag]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const status = btn.getAttribute("data-modal-ag");
      try {
        await invoke("set_ag_status_manual", { directory, email: targetAgEmail, status });
        showToast(
          status === "active"
            ? "Ditandai AG Aktif (Hijau)"
            : status === "suspended"
            ? "Ditandai AG Suspend (Merah)"
            : "Status AG direset",
          "success"
        );
        await loadDashboard(false);
        openEditStandardModal(directory, cleanSplitEmail);
      } catch (err) {
        showToast(String(err), "error");
      }
    });
  });

  el.modalDialog.querySelector(".accounts-box")?.addEventListener("click", async (e) => {
    const btn = e.target.closest("[data-action]");
    if (!btn) return;
    e.preventDefault();
    e.stopPropagation();
    const action = btn.getAttribute("data-action");
    if (action === "copy-email") {
      await handleCopyEmail(btn.getAttribute("data-email") || "", btn);
    } else if (action === "cycle-ag") {
      await cycleAgStatusManual(
        btn.getAttribute("data-dir"),
        btn.getAttribute("data-email") || "",
        btn.getAttribute("data-current") || ""
      );
      openEditStandardModal(directory, cleanSplitEmail);
    } else if (action === "scan-single-account") {
      const slotRaw = btn.getAttribute("data-slot");
      const targetDir = btn.getAttribute("data-dir");
      const prof = state.profiles.find((x) => x.directory === targetDir);
      closeModal();
      await startScanTargets(
        [
          {
            directory: targetDir,
            profileName: btn.getAttribute("data-profile-name") || directory,
            rawProfileName: prof ? prof.name : directory,
            email: btn.getAttribute("data-email") || "",
            authuser: slotRaw !== null && slotRaw !== "" ? Number(slotRaw) : 0,
          },
        ],
        state.settings.scanThreads || 3
      );
    } else if (action === "split-physical") {
      const email = btn.getAttribute("data-email") || "";
      try {
        const createdDir = await invoke("split_account_to_new_profile", { email });
        showToast(`Profil baru "${createdDir}" dibuka untuk login ${email}`, "success");
      } catch (err) {
        showToast(String(err), "error");
      }
    }
  });

  document.getElementById("formEditStandard").addEventListener("submit", async (e) => {
    e.preventDefault();
    const fd = new FormData(e.target);
    const enteredPlan = String(fd.get("planOverride") || "").trim();
    try {
      await invoke("update_profile_meta", {
        directory,
        update: {
          alias: String(fd.get("alias") || ""),
          group: String(fd.get("group") || ""),
          note: String(fd.get("note") || ""),
          startupUrl: String(fd.get("startupUrl") || ""),
          extraArgs: String(fd.get("extraArgs") || ""),
          planOverride: isSecondarySplit ? p.planOverride || "" : enteredPlan,
          proxyEnabled: fd.get("proxyEnabled") === "on",
          proxyRaw: String(fd.get("proxyRaw") || "").trim(),
          pinned: fd.get("pinned") === "on",
          accountEmail: isSecondarySplit ? cleanSplitEmail : "",
          accountPlanOverride: isSecondarySplit ? enteredPlan : null,
        },
      });
      closeModal();
      showToast("Metadata profil disimpan", "success");
      await loadDashboard(false);
    } catch (err) {
      showToast(String(err), "error");
    }
  });
}

function openDeleteProfileConfirmModal(directory) {
  const p = state.profiles.find((item) => item.directory === directory);
  if (!p) return;
  if (p.directory.toLowerCase() === "default") {
    showToast("Profil Default Chrome tidak boleh dihapus", "error");
    return;
  }

  const displayTitle = p.alias || p.name || p.directory;
  const emails = (p.accounts || [])
    .map((a) => a.email)
    .filter((em) => Boolean(em && em.trim()));
  if (emails.length === 0 && p.email) {
    emails.push(p.email);
  }
  const emailSummary = emails.length > 0 ? emails.join(", ") : "Tidak ada akun login";
  const isLoggedOut = isItemLoggedOut(p);
  const warningHtml = !isLoggedOut
    ? `<div class="delete-warning-box" role="alert"><strong>⚠️ Profil ini TIDAK sedang Logout!</strong><br/>Status saat ini: <strong>${esc(authLabel(p.authStatus))}</strong>. Yakin ingin menghapus profil ini secara permanen?</div>`
    : "";
  const confirmLabel = isLoggedOut ? "Hapus Permanen" : "Ya, Tetap Hapus";

  openModal(`
    <div class="modal-header">
      <h2>${isLoggedOut ? "Hapus Profil Chrome" : "⚠️ Peringatan: Profil Tidak Logout"}</h2>
      <button class="icon-btn-sm" data-close-modal>${ICONS.close}</button>
    </div>
    <div class="modal-body">
      ${warningHtml}
      <p style="color:var(--text-primary);font-size:13px;">
        Yakin ingin menghapus permanen profil <strong>${esc(displayTitle)}</strong>?
      </p>
      <div class="mode-preview-pill">
        <div><strong>Folder:</strong> ${esc(p.directory)}</div>
        <div><strong>Status:</strong> ${esc(authLabel(p.authStatus))}</div>
        <div><strong>Akun:</strong> ${esc(emailSummary)}</div>
      </div>
      <span class="form-hint" style="color:#fca5a5;">
        Folder profil Chrome beserta seluruh data login, cookie, dan riwayat di dalamnya akan dihapus permanen. Pastikan jendela Chrome untuk profil ini sudah ditutup sebelum menghapus.
      </span>
    </div>
    <div class="modal-footer">
      <button type="button" class="btn-secondary" data-close-modal autofocus>Batal</button>
      <button type="button" class="btn-danger" id="btnConfirmDeleteProfile">${ICONS.trash}<span>${confirmLabel}</span></button>
    </div>
  `);

  const confirmBtn = document.getElementById("btnConfirmDeleteProfile");
  confirmBtn.addEventListener("click", async () => {
    confirmBtn.disabled = true;
    confirmBtn.textContent = "Menghapus...";
    try {
      await invoke("delete_chrome_profile", { directory: p.directory });
      state.avatars.delete(p.directory);
      state.selectedProfiles.delete(`standard::${p.directory}`);
      closeModal();
      showToast(`Profil "${displayTitle}" (${p.directory}) berhasil dihapus`, "success");
      await loadDashboard(false);
    } catch (err) {
      confirmBtn.disabled = false;
      confirmBtn.innerHTML = `${ICONS.trash}<span>${confirmLabel}</span>`;
      showToast(String(err), "error");
    }
  });
}

function openDeleteCustomConfirmModal(id) {
  const targetCp = state.customProfiles.find((p) => p.id === id);
  if (!targetCp) return;
  const displayTitle = targetCp.name || targetCp.chromeName || id;
  const deleteFolder = Boolean(
    targetCp?.userDataDir?.toLowerCase().includes("proxy_profiles")
  );
  const isLoggedOut = isItemLoggedOut(targetCp);
  const warningHtml = !isLoggedOut
    ? `<div class="delete-warning-box" role="alert"><strong>⚠️ Profil custom ini TIDAK sedang Logout!</strong><br/>Status saat ini: <strong>${esc(authLabel(targetCp.authStatus))}</strong>. Yakin ingin menghapus profil ini?</div>`
    : "";
  const confirmLabel = isLoggedOut ? "Hapus Profil Custom" : "Ya, Tetap Hapus";

  openModal(`
    <div class="modal-header">
      <h2>${isLoggedOut ? "Hapus Profil Custom" : "⚠️ Peringatan: Profil Tidak Logout"}</h2>
      <button class="icon-btn-sm" data-close-modal>${ICONS.close}</button>
    </div>
    <div class="modal-body">
      ${warningHtml}
      <p style="color:var(--text-primary);font-size:13px;">
        Yakin ingin menghapus profil custom <strong>${esc(displayTitle)}</strong>?
      </p>
      <div class="mode-preview-pill">
        <div><strong>Status:</strong> ${esc(authLabel(targetCp.authStatus))}</div>
        <div><strong>Folder:</strong> ${esc(targetCp.userDataDir || "-")}</div>
      </div>
      <span class="form-hint" style="color:#fca5a5;">
        ${
          deleteFolder
            ? "Folder profil terkelola di proxy_profiles akan ikut dihapus permanen."
            : "Entri profil akan dihapus dari ChromeBox (folder asli di disk tetap aman)."
        }
      </span>
    </div>
    <div class="modal-footer">
      <button type="button" class="btn-secondary" data-close-modal autofocus>Batal</button>
      <button type="button" class="btn-danger" id="btnConfirmDeleteCustom">${ICONS.trash}<span>${confirmLabel}</span></button>
    </div>
  `);

  const confirmBtn = document.getElementById("btnConfirmDeleteCustom");
  confirmBtn.addEventListener("click", async () => {
    confirmBtn.disabled = true;
    confirmBtn.textContent = "Menghapus...";
    try {
      await invoke("delete_custom_profile", { id, deleteFolder });
      state.selectedProfiles.delete(`custom::${id}`);
      closeModal();
      showToast(`Profil custom "${displayTitle}" dihapus`, "success");
      await loadDashboard(false);
    } catch (err) {
      confirmBtn.disabled = false;
      confirmBtn.innerHTML = `${ICONS.trash}<span>${confirmLabel}</span>`;
      showToast(String(err), "error");
    }
  });
}

function openBulkDeleteConfirmModal(selectedItems) {
  if (!Array.isArray(selectedItems) || selectedItems.length === 0) return;
  const logoutItems = selectedItems.filter(isItemLoggedOut);
  const nonLogoutItems = selectedItems.filter((i) => !isItemLoggedOut(i));
  const hasNonLogout = nonLogoutItems.length > 0;

  const previewSource = hasNonLogout ? nonLogoutItems : selectedItems;
  const previewLimit = hasNonLogout ? 8 : 6;
  const previewRows = previewSource
    .slice(0, previewLimit)
    .map(
      (item) => `
        <div class="bulk-delete-row">
          <span class="bulk-delete-name">${esc(item.displayName)}</span>
          <span class="bulk-delete-meta">
            <span class="auth-pill auth-${esc(item.authStatus)}">${esc(authLabel(item.authStatus))}</span>
            <span>${esc(item.folderLabel)}</span>
          </span>
        </div>
      `
    )
    .join("");
  const extraCount = previewSource.length - previewLimit;
  const extraHtml =
    extraCount > 0
      ? `<div class="bulk-delete-more">... dan ${extraCount} profil ${hasNonLogout ? "tidak Logout " : ""}lainnya</div>`
      : "";

  const warningHtml = hasNonLogout
    ? `<div class="delete-warning-box" role="alert">${
        logoutItems.length === 0
          ? `Semua <strong>${nonLogoutItems.length} profil</strong> yang dipilih <strong>TIDAK sedang Logout</strong> (masih Login Aktif / Paused). Yakin ingin menghapus semuanya secara permanen?`
          : `<strong>${nonLogoutItems.length} dari ${selectedItems.length} profil</strong> yang dipilih <strong>TIDAK sedang Logout</strong> (masih Login Aktif / Paused), sedangkan ${logoutItems.length} lainnya berstatus Logout. Yakin ingin tetap menghapus semuanya?`
      }</div>`
    : "";

  openModal(`
    <div class="modal-header">
      <h2>${
        hasNonLogout
          ? "⚠️ Peringatan: Ada Profil Tidak Logout"
          : `Hapus ${selectedItems.length} Profil Logout`
      }</h2>
      <button class="icon-btn-sm" data-close-modal id="btnBulkDeleteClose">${ICONS.close}</button>
    </div>
    <div class="modal-body">
      ${warningHtml}
      <p style="color:var(--text-primary);font-size:13px;">
        ${
          hasNonLogout
            ? "Daftar profil yang TIDAK berstatus Logout:"
            : `Yakin ingin menghapus permanen <strong>${selectedItems.length} profil Logout</strong> yang dipilih?`
        }
      </p>
      <div class="bulk-delete-preview">${previewRows}${extraHtml}</div>
      <span class="form-hint" style="color:#fca5a5;">
        Folder profil Chrome beserta seluruh data login, cookie, dan riwayat di dalamnya akan dihapus permanen. Pastikan jendela Chrome profil terkait sudah ditutup.
      </span>
      <div id="bulkDeleteProgress" class="bulk-delete-progress hidden">
        <span id="bulkDeleteProgressText">Menghapus 0/${selectedItems.length}...</span>
        <div class="bulk-delete-track"><div class="bulk-delete-fill" id="bulkDeleteProgressFill"></div></div>
      </div>
    </div>
    <div class="modal-footer">
      <button type="button" class="btn-secondary" data-close-modal id="btnBulkDeleteCancel" autofocus>Batal</button>
      ${
        hasNonLogout && logoutItems.length > 0
          ? `<button type="button" class="btn-secondary" id="btnBulkDeleteLogoutOnly">Hapus yang Logout Saja (${logoutItems.length})</button>`
          : ""
      }
      <button type="button" class="btn-danger" id="btnBulkDeleteAll">${ICONS.trash}<span>${
    hasNonLogout
      ? `Ya, Tetap Hapus Semua (${selectedItems.length})`
      : `Hapus Permanen (${selectedItems.length})`
  }</span></button>
    </div>
  `);

  const executeBulkDelete = async (targets) => {
    const btnAll = document.getElementById("btnBulkDeleteAll");
    const btnLogoutOnly = document.getElementById("btnBulkDeleteLogoutOnly");
    const btnCancel = document.getElementById("btnBulkDeleteCancel");
    const btnClose = document.getElementById("btnBulkDeleteClose");
    const progWrap = document.getElementById("bulkDeleteProgress");
    const progText = document.getElementById("bulkDeleteProgressText");
    const progFill = document.getElementById("bulkDeleteProgressFill");

    if (btnAll) btnAll.disabled = true;
    if (btnLogoutOnly) btnLogoutOnly.disabled = true;
    if (btnCancel) btnCancel.disabled = true;
    if (btnClose) btnClose.disabled = true;
    progWrap?.classList.remove("hidden");

    let deleted = 0;
    let failed = 0;
    const total = targets.length;
    for (let i = 0; i < total; i++) {
      const item = targets[i];
      if (progText) progText.textContent = `Menghapus ${i + 1}/${total}: ${item.displayName}...`;
      try {
        if (item.kind === "custom") {
          const deleteFolder = Boolean(
            item.customUserDataDir?.toLowerCase().includes("proxy_profiles")
          );
          await invoke("delete_custom_profile", { id: item.id, deleteFolder });
        } else {
          await invoke("delete_chrome_profile", { directory: item.directory });
          state.avatars.delete(item.directory);
        }
        state.selectedProfiles.delete(selectionKeyOf(item));
        deleted += 1;
      } catch (err) {
        failed += 1;
        console.warn("Gagal hapus profil:", item.displayName, err);
      }
      if (progFill) progFill.style.width = `${Math.round(((i + 1) / total) * 100)}%`;
    }

    closeModal();
    await loadDashboard(false);
    if (failed > 0) {
      showToast(
        `${deleted} profil dihapus, ${failed} gagal — pastikan jendela Chrome profil tsb sudah ditutup`,
        "error"
      );
    } else {
      showToast(`${deleted} profil berhasil dihapus`, "success");
    }
  };

  document.getElementById("btnBulkDeleteAll")?.addEventListener("click", () => {
    executeBulkDelete(selectedItems);
  });
  document.getElementById("btnBulkDeleteLogoutOnly")?.addEventListener("click", () => {
    executeBulkDelete(logoutItems);
  });
}

function openCustomProfileModal(existingId = null) {
  const existing = existingId ? state.customProfiles.find((p) => p.id === existingId) : null;
  const groupOptions = state.groups.map((g) => `<option value="${esc(g)}"></option>`).join("");

  openModal(`
    <div class="modal-header">
      <h2>${existing ? "Edit Profil Custom" : "Tambah Profil Custom (--user-data-dir)"}</h2>
      <button class="icon-btn-sm" data-close-modal>${ICONS.close}</button>
    </div>
    <form id="formCustomProfile">
      <div class="modal-body">
        <div class="form-field">
          <label>Nama Profil</label>
          <input type="text" name="name" required value="${esc(existing?.name || "")}" placeholder="Contoh: Chrome Portable 01" />
        </div>
        <div class="form-field">
          <label>Path Folder User Data</label>
          <input type="text" name="userDataDir" required value="${esc(existing?.userDataDir || "")}" placeholder="D:\\ChromeProfiles\\Akun01" />
          <span class="form-hint">Folder akan dibuat otomatis oleh Chrome jika belum ada.</span>
        </div>
        <div class="form-field">
          <label>Plan Google (kosongkan = deteksi otomatis Chrome)</label>
          <input type="text" name="planOverride" list="customPlanPresets" value="${esc(existing?.planOverride || "")}" placeholder="Otomatis: ${esc(existing?.detectedPlan || "Tidak ada")}" />
          <datalist id="customPlanPresets">
            <option value="AI Ultra"></option>
            <option value="AI Pro"></option>
            <option value="AI Plus"></option>
            <option value="Google One"></option>
            <option value="Workspace"></option>
            <option value="Student Pro"></option>
            <option value="Free"></option>
          </datalist>
        </div>
        <div class="form-field">
          <label>Grup / Tag</label>
          <input type="text" name="group" list="customGroupList" value="${esc(existing?.group || "")}" placeholder="Opsional" />
          <datalist id="customGroupList">${groupOptions}</datalist>
        </div>
        <div class="form-field">
          <label>Catatan</label>
          <input type="text" name="note" value="${esc(existing?.note || "")}" placeholder="Opsional" />
        </div>
        <div class="form-field">
          <label>URL Awal (opsional)</label>
          <input type="text" name="startupUrl" value="${esc(existing?.startupUrl || "")}" placeholder="https://..." />
        </div>
        <div class="form-field">
          <label>Argumen CLI Tambahan (opsional)</label>
          <input type="text" name="extraArgs" value="${esc(existing?.extraArgs || "")}" placeholder='--lang=id' />
        </div>
        <div class="proxy-inline-card">
          <div class="proxy-inline-head">
            <label class="checkbox-row" style="margin:0;">
              <input type="checkbox" name="proxyEnabled" id="customProxyEnabled" ${existing?.proxyEnabled ? "checked" : ""} />
              <span>Aktifkan Proxy Profil Ini</span>
            </label>
            <div style="display:flex;gap:6px;">
              <button type="button" class="mini-pill-btn gray" id="btnCustomPickPoolProxy">Ambil / Generate</button>
              <button type="button" class="mini-pill-btn green" id="btnCustomTestProxy">Tes Proxy</button>
            </div>
          </div>
          <div class="form-field" style="margin-top:8px;">
            <input type="text" name="proxyRaw" id="customProxyRaw" value="${esc(existing?.proxyRaw || "")}" placeholder="Kosongkan = pakai pool, atau host:port:user:pass / socks5://..." />
            <span class="form-hint" id="customProxyTestResult">${existing?.proxyRaw ? `Preview: ${esc(maskProxyPreview(existing.proxyRaw))}` : "Mendukung host:port:user:pass, user:pass@host:port, http://, socks5://"}</span>
          </div>
        </div>
        <label class="checkbox-row">
          <input type="checkbox" name="pinned" ${existing?.pinned ? "checked" : ""} />
          <span>Sematkan di Favorit</span>
        </label>
      </div>
      <div class="modal-footer">
        <button type="button" class="btn-secondary" data-close-modal>Batal</button>
        <button type="submit" class="btn-primary">Simpan</button>
      </div>
    </form>
  `);

  bindProfileProxyTestButtons("customProxyEnabled", "customProxyRaw", "customProxyTestResult", "btnCustomPickPoolProxy", "btnCustomTestProxy");

  document.getElementById("formCustomProfile").addEventListener("submit", async (e) => {
    e.preventDefault();
    const fd = new FormData(e.target);
    try {
      await invoke("save_custom_profile", {
        profile: {
          id: existing ? existing.id : "",
          name: String(fd.get("name") || ""),
          userDataDir: String(fd.get("userDataDir") || ""),
          group: String(fd.get("group") || ""),
          note: String(fd.get("note") || ""),
          startupUrl: String(fd.get("startupUrl") || ""),
          extraArgs: String(fd.get("extraArgs") || ""),
          proxyEnabled: fd.get("proxyEnabled") === "on",
          proxyRaw: String(fd.get("proxyRaw") || "").trim(),
          planOverride: String(fd.get("planOverride") || "").trim(),
          pinned: fd.get("pinned") === "on",
          lastLaunched: existing?.lastLaunched || 0,
          launchCount: existing?.launchCount || 0,
        },
      });
      closeModal();
      showToast("Profil custom tersimpan", "success");
      await loadDashboard(false);
    } catch (err) {
      showToast(String(err), "error");
    }
  });
}

function openAddGroupModal() {
  openModal(`
    <div class="modal-header">
      <h2>Buat Grup Baru</h2>
      <button class="icon-btn-sm" data-close-modal>${ICONS.close}</button>
    </div>
    <form id="formAddGroup">
      <div class="modal-body">
        <div class="form-field">
          <label>Nama Grup</label>
          <input type="text" name="name" required placeholder="Contoh: Kerja, Sosmed, Proyek A" />
        </div>
      </div>
      <div class="modal-footer">
        <button type="button" class="btn-secondary" data-close-modal>Batal</button>
        <button type="submit" class="btn-primary">Buat Grup</button>
      </div>
    </form>
  `);

  document.getElementById("formAddGroup").addEventListener("submit", async (e) => {
    e.preventDefault();
    const fd = new FormData(e.target);
    const name = String(fd.get("name") || "").trim();
    if (!name) return;
    try {
      await invoke("create_group", { name });
      closeModal();
      showToast(`Grup "${name}" dibuat`, "success");
      await loadDashboard(false);
    } catch (err) {
      showToast(String(err), "error");
    }
  });
}

function detectAccountInputPreview(raw) {
  const line = String(raw || "")
    .trim()
    .replace(/^[\uFEFF\u200B\u200C\u200D]+|[\uFEFF\u200B\u200C\u200D]+$/g, "");
  if (!line) {
    return {
      mode: "blank",
      cls: "mode-blank",
      text: "Mode: Profil kosong biasa (tanpa email atau login otomatis)",
      btnLabel: "Buat dan Buka Chrome",
    };
  }
  const sep = line.includes("|") ? "|" : line.includes("----") ? "----" : null;
  if (sep) {
    const parts = line.split(sep).map((p) => p.trim());
    let email = parts[0] || "";
    if (email && !email.includes("@") && /^[A-Za-z0-9][A-Za-z0-9._+-]{2,63}$/.test(email)) {
      email = `${email}@gmail.com`;
    }
    const password = parts[1] || "";
    let totp = parts[2] || "";
    if (parts.length >= 4 && sep === "|" && totp.includes("@") && !parts[3].includes("@") && parts[3]) {
      totp = parts[3];
    } else if (sep === "----" && parts.length >= 4 && parts[3]) {
      totp = parts[3];
    }
    const cleanTotp = totp.replace(/[^A-Za-z2-7]/g, "");
    if (email && password) {
      return {
        mode: "auto_login",
        cls: cleanTotp ? "mode-auto-totp" : "mode-auto",
        text: cleanTotp
          ? `Mode: Auto-Login Gmail + Auto TOTP 2FA — ${email}`
          : `Mode: Auto-Login Gmail (tanpa TOTP) — ${email}`,
        btnLabel: "Buat Profil & Auto-Login",
      };
    }
    if (email.includes("@")) {
      return {
        mode: "email_only",
        cls: "mode-email",
        text: `Mode: Simpan email saja (tanpa login otomatis) — ${email}`,
        btnLabel: "Buat dan Buka Chrome",
      };
    }
  }
  if (line.includes("@") && !/\s/.test(line)) {
    return {
      mode: "email_only",
      cls: "mode-email",
      text: `Mode: Simpan email saja (tanpa login otomatis) — ${line}`,
      btnLabel: "Buat dan Buka Chrome",
    };
  }
  return {
    mode: "blank",
    cls: "mode-blank",
    text: "Format tidak dikenali sebagai email/akun — akan dibuat profil kosong biasa",
    btnLabel: "Buat dan Buka Chrome",
  };
}

function bindProfileProxyTestButtons(enabledId, rawId, resultId, pickBtnId, testBtnId) {
  const chkEl = document.getElementById(enabledId);
  const rawEl = document.getElementById(rawId);
  const resEl = document.getElementById(resultId);
  const pickBtn = document.getElementById(pickBtnId);
  const testBtn = document.getElementById(testBtnId);

  rawEl?.addEventListener("input", () => {
    const val = rawEl.value.trim();
    if (!resEl) return;
    resEl.style.color = "";
    resEl.textContent = val
      ? `Preview: ${maskProxyPreview(val)}`
      : "Mendukung host:port:user:pass, user:pass@host:port, http://, socks5://";
  });

  pickBtn?.addEventListener("click", async () => {
    const cfg = state.proxyConfig || {};
    if (cfg.source === "flashproxy_api") {
      if (!cfg.flashproxyApiKey || !cfg.flashproxyPlanId) {
        showToast("Atur API Key & Plan FlashProxy di Pengaturan → Proxy terlebih dahulu", "error");
        return;
      }
      pickBtn.disabled = true;
      const prev = pickBtn.textContent;
      pickBtn.textContent = "Generating...";
      try {
        const format = cfg.flashproxyProtocol === "socks5" ? "url" : "hostport";
        let proxies = [];
        try {
          proxies = await invoke("flashproxy_generate", {
            apiKey: cfg.flashproxyApiKey,
            planId: cfg.flashproxyPlanId,
            count: 1,
            country: cfg.flashproxyCountry || "",
            session: cfg.flashproxySession || "rotating",
            stickyMinutes: cfg.flashproxyStickyMinutes || 30,
            protocol: cfg.flashproxyProtocol || "http",
            format,
          });
        } catch (genErr) {
          proxies = await invoke("flashproxy_fixed_ips", {
            apiKey: cfg.flashproxyApiKey,
            planId: cfg.flashproxyPlanId,
            protocol: cfg.flashproxyProtocol || "http",
            limit: 1,
          }).catch(() => {
            throw genErr;
          });
        }
        if (proxies && proxies.length > 0 && rawEl) {
          rawEl.value = proxies[0];
          rawEl.dispatchEvent(new Event("input"));
          if (chkEl) chkEl.checked = true;
          showToast("Proxy baru berhasil di-generate dari FlashProxy API", "success");
        }
      } catch (err) {
        showToast(String(err), "error");
      } finally {
        pickBtn.disabled = false;
        pickBtn.textContent = prev;
      }
      return;
    }

    const pool = cfg.pool || [];
    if (pool.length === 0) {
      showToast("Daftar proxy di Pengaturan masih kosong.", "error");
      return;
    }
    const idx = (cfg.nextIndex || 0) % pool.length;
    const chosen = pool[idx];
    state.proxyConfig.nextIndex = (idx + 1) % pool.length;
    if (rawEl) {
      rawEl.value = chosen;
      rawEl.dispatchEvent(new Event("input"));
    }
    if (chkEl) chkEl.checked = true;
  });

  testBtn?.addEventListener("click", async () => {
    const raw = (rawEl?.value || "").trim() || getNextPoolProxyPreview();
    if (!raw) {
      showToast("Masukkan alamat proxy terlebih dahulu atau isi daftar pool", "error");
      return;
    }
    testBtn.disabled = true;
    const prevText = testBtn.textContent;
    testBtn.textContent = "Mengetes...";
    if (resEl) {
      resEl.style.color = "#93c5fd";
      resEl.textContent = "Menghubungi proxy & mengecek IP keluar...";
    }
    try {
      const r = await invoke("test_proxy", { proxyRaw: raw });
      if (r.ok) {
        const loc = [r.city, r.country || r.countryCode].filter(Boolean).join(", ");
        const isp = r.isp ? ` • ${r.isp}` : "";
        if (resEl) {
          resEl.style.color = "#4ade80";
          resEl.textContent = `OK: IP ${r.ip}${loc ? ` (${loc})` : ""}${isp} • ${r.latencyMs}ms`;
        }
      } else {
        if (resEl) {
          resEl.style.color = "#fca5a5";
          resEl.textContent = `Gagal: ${r.error || "Tidak terhubung"}`;
        }
      }
    } catch (err) {
      if (resEl) {
        resEl.style.color = "#fca5a5";
        resEl.textContent = `Error: ${err}`;
      }
    } finally {
      testBtn.disabled = false;
      testBtn.textContent = prevText;
    }
  });
}

function getExistingEmailsSet() {
  const set = new Set();
  const add = (val) => {
    const clean = String(val || "").trim().toLowerCase();
    if (clean && clean.includes("@")) set.add(clean);
  };
  // Only include emails actually signed into Chrome (logged_in or paused),
  // never empty/logged_out folders left behind by previous QR/failed attempts.
  for (const p of state.profiles || []) {
    if (p.authStatus && p.authStatus !== "logged_out") {
      add(p.email);
    }
    for (const a of p.accounts || []) {
      if (a.status && a.status !== "logged_out") {
        add(a.email);
      }
    }
  }
  for (const cp of state.customProfiles || []) {
    if (cp.authStatus && cp.authStatus !== "logged_out") {
      add(cp.email);
    }
    for (const a of cp.accounts || []) {
      if (a.status && a.status !== "logged_out") {
        add(a.email);
      }
    }
  }
  return set;
}

function parseBulkPreviewStats(raw) {
  const seen = new Set();
  const existingSet = getExistingEmailsSet();
  let withTotp = 0;
  let noTotp = 0;
  let emailOnly = 0;
  let existingCount = 0;
  let duplicates = 0;
  let invalid = 0;

  for (const rawLine of String(raw || "").split(/\r?\n/)) {
    const line = rawLine
      .trim()
      .replace(/^[\uFEFF\u200B\u200C\u200D]+|[\uFEFF\u200B\u200C\u200D]+$/g, "")
      .trim();
    if (!line || line.startsWith("#") || line.startsWith("//")) continue;
    const sep = line.includes("|") ? "|" : line.includes("----") ? "----" : null;
    let email = "";
    let kind = "invalid";
    if (sep) {
      const parts = line.split(sep).map((p) => p.trim());
      let em = parts[0] || "";
      if (em && !em.includes("@") && /^[A-Za-z0-9][A-Za-z0-9._+-]{2,63}$/.test(em)) {
        em = `${em}@gmail.com`;
      }
      const pw = parts[1] || "";
      let totp = parts[2] || "";
      if (parts.length >= 4 && sep === "|" && totp.includes("@") && !parts[3].includes("@") && parts[3]) {
        totp = parts[3];
      } else if (sep === "----" && parts.length >= 4 && parts[3]) {
        totp = parts[3];
      }
      const cleanTotp = totp.replace(/[^A-Za-z2-7]/g, "");
      if (em && pw) {
        email = em;
        kind = cleanTotp ? "totp" : "login";
      } else if (em.includes("@")) {
        email = em;
        kind = "email";
      }
    } else if (line.includes("@") && !/\s/.test(line)) {
      email = line;
      kind = "email";
    }
    if (kind === "invalid" || !email) {
      invalid += 1;
      continue;
    }
    const key = email.toLowerCase();
    if (seen.has(key)) {
      duplicates += 1;
      continue;
    }
    seen.add(key);
    if (existingSet.has(key)) existingCount += 1;
    if (kind === "totp") withTotp += 1;
    else if (kind === "login") noTotp += 1;
    else emailOnly += 1;
  }
  return {
    total: withTotp + noTotp + emailOnly,
    withTotp,
    noTotp,
    emailOnly,
    existingCount,
    duplicates,
    invalid,
  };
}

function renderBulkCreateBar() {
  if (!el.bulkCreateBar) return;
  const b = state.bulkCreate;
  if (!b || (!b.running && (!b.results || b.results.length === 0) && b.total === 0)) {
    el.bulkCreateBar.classList.add("hidden");
    el.bulkCreateBar.innerHTML = "";
    return;
  }
  const pct = b.total > 0 ? Math.min(100, Math.round((b.completed / b.total) * 100)) : 0;
  const activeText = b.running
    ? `${b.paused ? "Dijeda" : `Memproses ${b.currentIndex}/${b.total}`}${b.currentEmail ? ` — ${b.currentEmail}` : ""}`
    : `Bulk Buat Profil Selesai (${b.completed}/${b.total})`;

  const controls = b.running
    ? `
      <button type="button" class="btn-secondary" id="btnBulkPause">${b.paused ? "Lanjut" : "Pause"}</button>
      <button type="button" class="btn-secondary" id="btnBulkSkip">Skip Akun Ini</button>
      <button type="button" class="btn-secondary" id="btnBulkRecap">Rekap</button>
      <button type="button" class="btn-danger" id="btnBulkStop">Stop</button>
    `
    : `
      <button type="button" class="btn-primary" id="btnBulkRecap">Lihat Rekap &amp; Salin</button>
      <button type="button" class="btn-secondary" id="btnBulkDismiss">Tutup</button>
    `;

  el.bulkCreateBar.innerHTML = `
    <div class="scan-bar-head">
      <div class="scan-stats">
        <strong>${esc(activeText)}</strong>
        <span>Progres: <strong>${b.completed} / ${b.total}</strong> (${pct}%)</span>
        <span class="scan-stat-green">Sukses: ${b.successCount || 0}</span>
        <span class="scan-stat-amber">Verif QR: ${b.qrCount || 0}</span>
        <span class="scan-stat-red">Gagal: ${b.failedCount || 0}</span>
        ${b.skippedCount ? `<span>Skip: ${b.skippedCount}</span>` : ""}
      </div>
      <div style="display:flex;gap:6px;flex-wrap:wrap;">${controls}</div>
    </div>
    <div class="scan-progress-track">
      <div class="scan-progress-fill" style="width:${pct}%"></div>
    </div>
    ${b.currentStep ? `<div style="margin-top:6px;font-size:12px;color:var(--text-secondary);">${esc(b.currentStep)}</div>` : ""}
  `;
  el.bulkCreateBar.classList.remove("hidden");
}

function openBulkRecapModal() {
  const b = state.bulkCreate || { results: [] };
  const results = Array.isArray(b.results) ? b.results : [];
  let activeFilter = "all";

  const copyByStatus = async (status, label) => {
    const lines = results.filter((r) => r.status === status).map((r) => r.rawLine || r.email);
    if (lines.length === 0) {
      showToast(`Tidak ada akun pada kategori ${label}`, "info");
      return;
    }
    if (await copyTextToClipboard(lines.join("\n"))) {
      showToast(`${lines.length} akun (${label}) disalin ke clipboard`, "success");
    }
  };

  const renderModal = () => {
    const filtered = activeFilter === "all" ? results : results.filter((r) => r.status === activeFilter);
    const badgeMeta = (st) => {
      if (st === "success") return { cls: "ok", label: "Sukses" };
      if (st === "needs_qr") return { cls: "qr", label: "Verif QR" };
      if (st === "failed") return { cls: "fail", label: "Gagal" };
      return { cls: "skip", label: "Skip" };
    };

    const listHtml =
      filtered.length === 0
        ? `<div class="log-empty">Belum ada hasil pada filter ini.</div>`
        : filtered
            .map((r) => {
              const bm = badgeMeta(r.status);
              const meta = [r.directory || "-", r.groupAssigned ? `Grup: ${r.groupAssigned}` : "", r.reason || ""]
                .filter(Boolean)
                .join(" • ");
              return `
                <div class="bulk-recap-row">
                  <div class="bulk-recap-main">
                    <div class="bulk-recap-email">#${r.index} ${esc(r.email)}</div>
                    <div class="bulk-recap-sub">${esc(meta)}</div>
                  </div>
                  <span class="bulk-status-badge ${bm.cls}">${bm.label}</span>
                </div>
              `;
            })
            .join("");

    openModal(`
      <div class="modal-header">
        <h2>Rekap Bulk Buat Profil (${results.length}/${b.total || results.length})</h2>
        <button type="button" class="icon-btn-sm" data-close-modal aria-label="Tutup modal">${ICONS.close}</button>
      </div>
      <div class="modal-body">
        <div class="bulk-recap-filters" id="bulkRecapFilters">
          <button type="button" class="log-filter-chip ${activeFilter === "all" ? "active" : ""}" data-bulk-filter="all">Semua (${results.length})</button>
          <button type="button" class="log-filter-chip ${activeFilter === "needs_qr" ? "active" : ""}" data-bulk-filter="needs_qr">Perlu Verif QR (${b.qrCount || 0})</button>
          <button type="button" class="log-filter-chip ${activeFilter === "failed" ? "active" : ""}" data-bulk-filter="failed">Gagal (${b.failedCount || 0})</button>
          <button type="button" class="log-filter-chip ${activeFilter === "success" ? "active" : ""}" data-bulk-filter="success">Sukses (${b.successCount || 0})</button>
          <button type="button" class="log-filter-chip ${activeFilter === "skipped" ? "active" : ""}" data-bulk-filter="skipped">Skip (${b.skippedCount || 0})</button>
        </div>
        <div class="bulk-recap-list">${listHtml}</div>
      </div>
      <div class="modal-footer modal-footer-split">
        <div style="display:flex;gap:6px;flex-wrap:wrap;">
          <button type="button" class="mini-pill-btn gray" id="btnRecapCopyQr">Salin Verif QR</button>
          <button type="button" class="mini-pill-btn gray" id="btnRecapCopyFailed">Salin Gagal</button>
          <button type="button" class="mini-pill-btn gray" id="btnRecapCopySkipped">Salin Skip</button>
          <button type="button" class="mini-pill-btn green" id="btnRecapCopySuccess">Salin Sukses</button>
        </div>
        <button type="button" class="btn-secondary" data-close-modal>Tutup</button>
      </div>
    `);
    el.modalDialog.classList.add("modal-dialog-wide");

    el.modalDialog.querySelector("#bulkRecapFilters")?.addEventListener("click", (ev) => {
      const btn = ev.target.closest("[data-bulk-filter]");
      if (!btn) return;
      activeFilter = btn.getAttribute("data-bulk-filter") || "all";
      renderModal();
    });
    el.modalDialog.querySelector("#btnRecapCopyQr")?.addEventListener("click", () => copyByStatus("needs_qr", "Verif QR"));
    el.modalDialog.querySelector("#btnRecapCopyFailed")?.addEventListener("click", () => copyByStatus("failed", "Gagal"));
    el.modalDialog.querySelector("#btnRecapCopySkipped")?.addEventListener("click", () => copyByStatus("skipped", "Skip"));
    el.modalDialog.querySelector("#btnRecapCopySuccess")?.addEventListener("click", () => copyByStatus("success", "Sukses"));
  };

  renderModal();
}

function openNewChromeProfileModal(initialTab = "single") {
  let activeTab = initialTab === "bulk" ? "bulk" : "single";
  const configured = isProxyConfigured();
  const defaultUseProxy = Boolean(state.proxyConfig?.defaultEnabled && configured);
  const sourceSummary = getProxySourceSummary();
  const groupOptions = (state.groups || []).map((g) => `<option value="${esc(g)}"></option>`).join("");

  openModal(`
    <div class="modal-header">
      <h2>Buat Profil Chrome Baru</h2>
      <button type="button" class="icon-btn-sm" data-close-modal aria-label="Tutup modal">${ICONS.close}</button>
    </div>
    <div class="modal-tabs" role="tablist">
      <button type="button" class="modal-tab-btn ${activeTab === "single" ? "active" : ""}" data-new-prof-tab="single" role="tab" aria-selected="${activeTab === "single"}">Satu Profil</button>
      <button type="button" class="modal-tab-btn ${activeTab === "bulk" ? "active" : ""}" data-new-prof-tab="bulk" role="tab" aria-selected="${activeTab === "bulk"}">Bulk (50+ Akun)</button>
    </div>

    <form id="formNewChromeProfile" class="${activeTab === "single" ? "" : "hidden"}">
      <div class="modal-body">
        <div class="form-field">
          <label for="newProfileAccountInput">Email atau Akun Auto-Login (opsional)</label>
          <input
            type="text"
            name="accountInput"
            id="newProfileAccountInput"
            autocomplete="off"
            spellcheck="false"
            placeholder="email@gmail.com  atau  email@gmail.com|password|totp_secret"
          />
          <div id="newProfileModeHint" class="mode-preview-pill mode-blank">
            Mode: Profil kosong biasa (tanpa email atau login otomatis)
          </div>
          <span class="form-hint">Isi email saja untuk simpan label tanpa login. Isi <code>email|password|totp</code> untuk auto-login ke Gmail beserta kode 2FA TOTP otomatis.</span>
        </div>
        <div class="form-field">
          <label for="newProfileFolderInput">Nama Folder Profil (opsional)</label>
          <input type="text" name="folderName" id="newProfileFolderInput" placeholder="Kosongkan untuk otomatis (Profile N berikutnya)" />
        </div>
        <label class="checkbox-row">
          <input type="checkbox" id="newProfileSkipDuplicate" checked />
          <span>Auto-skip jika email sudah Login di profil ChromeBox</span>
        </label>
        <div class="proxy-inline-card">
          <div class="proxy-inline-head">
            <label class="checkbox-row" style="margin:0;">
              <input type="checkbox" id="newProfileUseProxy" ${defaultUseProxy ? "checked" : ""} />
              <span>Gunakan Proxy (terisolasi per profil)</span>
            </label>
            <button type="button" class="mini-pill-btn gray" id="btnNewProfileOpenSettingsProxy">Atur di Pengaturan</button>
          </div>
          <div id="newProfileProxyBody" class="${defaultUseProxy ? "" : "hidden"}" style="margin-top:8px;display:flex;flex-direction:column;gap:8px;">
            <div class="mode-preview-pill mode-email" style="margin-top:0;">${esc(sourceSummary)}</div>
            <input
              type="text"
              id="newProfileProxyOverride"
              autocomplete="off"
              spellcheck="false"
              placeholder="Opsional: isi proxy manual untuk profil ini saja, atau kosongkan = pakai Pengaturan"
            />
            <span class="form-hint">Jika memakai FlashProxy API di Pengaturan, proxy akan otomatis di-generate saat profil dibuat.</span>
          </div>
        </div>
      </div>
      <div class="modal-footer modal-footer-split">
        <button type="button" id="btnCreateGmailProfile" class="btn-gmail" title="Buat profil baru dan langsung buka halaman daftar Gmail">${ICONS.mailPlus}<span>Create Gmail</span></button>
        <div style="display:flex;gap:8px;">
          <button type="button" class="btn-secondary" data-close-modal>Batal</button>
          <button type="submit" id="btnSubmitNewProfile" class="btn-primary">Buat dan Buka Chrome</button>
        </div>
      </div>
    </form>

    <form id="formBulkCreateProfiles" class="${activeTab === "bulk" ? "" : "hidden"}">
      <div class="modal-body">
        <div class="form-field">
          <label for="bulkAccountsTextarea">Daftar Akun (1 baris per akun — bisa 50+, 100+, dst.)</label>
          <span id="bulkAccountsHint" class="form-hint">Mendukung <code>email|password|2fa</code>, <code>----</code>, atau email saja. Nama profil otomatis diubah sesuai email masing-masing.</span>
          <textarea
            id="bulkAccountsTextarea"
            class="proxy-textarea bulk-textarea"
            rows="8"
            aria-describedby="bulkAccountsHint"
            spellcheck="false"
            placeholder="akun01@gmail.com|Password123|JBSWY3DPEHPK3PXP&#10;akun02@gmail.com|Password456|JBSWY3DPEHPK3PXP&#10;akun03@gmail.com"
          ></textarea>
          <div id="bulkPreviewPill" class="mode-preview-pill mode-blank">
            0 akun siap diproses (proses antrean 1-per-1)
          </div>
        </div>

        <div class="form-field">
          <label for="bulkGroupInput">Grup untuk akun sukses (opsional)</label>
          <input type="text" id="bulkGroupInput" list="bulkGroupDatalist" placeholder="Contoh: Batch 1, Akun Gmail Baru" />
          <datalist id="bulkGroupDatalist">${groupOptions}</datalist>
        </div>

        <div class="proxy-inline-card">
          <div class="proxy-inline-head">
            <label class="checkbox-row" style="margin:0;">
              <input type="checkbox" id="bulkUseProxy" ${defaultUseProxy ? "checked" : ""} />
              <span>Gunakan Proxy (rotasi per profil dari Pengaturan)</span>
            </label>
            <button type="button" class="mini-pill-btn gray" id="btnBulkOpenSettingsProxy">Atur Proxy</button>
          </div>
          <div class="form-hint" style="margin-top:6px;">${esc(sourceSummary)}</div>
        </div>

        <div class="bulk-options-grid">
          <label class="checkbox-row">
            <input type="checkbox" id="bulkSkipExisting" checked />
            <span>Auto-skip otomatis jika email sudah Login di profil ChromeBox (yang belum login tetap diproses ulang)</span>
          </label>
          <label class="checkbox-row">
            <input type="checkbox" id="bulkAutoSkipManual" checked />
            <span>Auto-skip cepat jika kena Verif QR / Barcode / HP / CAPTCHA</span>
          </label>
          <label class="checkbox-row">
            <input type="checkbox" id="bulkAutoSolveCaptcha" checked />
            <span>Auto-solve reCAPTCHA (centang otomatis + audio Deepgram) sebelum skip</span>
          </label>
          <label class="checkbox-row">
            <input type="checkbox" id="bulkAutoTagGroups" checked />
            <span>Tandai grup otomatis (<code>Perlu Verif QR</code> &amp; <code>Login Gagal</code>) — nama profil tetap sesuai email</span>
          </label>
          <label class="checkbox-row">
            <input type="checkbox" id="bulkCloseOnFinish" checked />
            <span>Tutup jendela Chrome setelah 1 akun selesai / skip (hemat RAM untuk 50+ akun)</span>
          </label>
          <label class="checkbox-row">
            <input type="checkbox" id="bulkDeleteHardFail" />
            <span>Hapus profil otomatis jika gagal permanen (password salah / akun dinonaktifkan)</span>
          </label>
        </div>
      </div>
      <div class="modal-footer modal-footer-split">
        <span class="form-hint" style="margin:0;">Berjalan 1-per-1 agar aman &amp; stabil.</span>
        <div style="display:flex;gap:8px;">
          <button type="button" class="btn-secondary" data-close-modal>Batal</button>
          <button type="submit" id="btnSubmitBulkCreate" class="btn-primary" disabled>Mulai Bulk (0 Akun)</button>
        </div>
      </div>
    </form>
  `);

  const formSingle = document.getElementById("formNewChromeProfile");
  const formBulk = document.getElementById("formBulkCreateProfiles");
  const syncTabs = (tab) => {
    activeTab = tab;
    el.modalDialog.classList.toggle("modal-dialog-wide", tab === "bulk");
    el.modalDialog.querySelectorAll("[data-new-prof-tab]").forEach((btn) => {
      const on = btn.getAttribute("data-new-prof-tab") === tab;
      btn.classList.toggle("active", on);
      btn.setAttribute("aria-selected", on ? "true" : "false");
    });
    formSingle?.classList.toggle("hidden", tab !== "single");
    formBulk?.classList.toggle("hidden", tab !== "bulk");
  };
  el.modalDialog.querySelectorAll("[data-new-prof-tab]").forEach((btn) => {
    btn.addEventListener("click", () => syncTabs(btn.getAttribute("data-new-prof-tab") || "single"));
  });
  syncTabs(activeTab);

  // Single profile wiring
  const accInput = document.getElementById("newProfileAccountInput");
  const folderInput = document.getElementById("newProfileFolderInput");
  const skipDupChk = document.getElementById("newProfileSkipDuplicate");
  const modeHint = document.getElementById("newProfileModeHint");
  const submitBtn = document.getElementById("btnSubmitNewProfile");
  const useProxyChk = document.getElementById("newProfileUseProxy");
  const proxyBody = document.getElementById("newProfileProxyBody");
  const proxyOverrideInput = document.getElementById("newProfileProxyOverride");
  const createGmailBtn = document.getElementById("btnCreateGmailProfile");

  const syncProxySection = () => {
    proxyBody.classList.toggle("hidden", !Boolean(useProxyChk.checked));
  };
  useProxyChk.addEventListener("change", syncProxySection);
  syncProxySection();

  document.getElementById("btnNewProfileOpenSettingsProxy")?.addEventListener("click", () => {
    openSettingsModal("proxy");
  });

  const updatePreview = () => {
    const rawAcc = accInput.value.trim();
    const rawFolder = folderInput.value.trim();
    const candidate =
      rawAcc || (rawFolder && (rawFolder.includes("|") || rawFolder.includes("----") || (rawFolder.includes("@") && !/\s/.test(rawFolder))) ? rawFolder : "");
    const info = detectAccountInputPreview(candidate);
    const parsedEmailMatch = String(info.text || "").match(/[\w.+-]+@[\w.-]+\.\w+/);
    const typedEmail = parsedEmailMatch ? parsedEmailMatch[0].toLowerCase() : "";
    const alreadyExists = Boolean(typedEmail && getExistingEmailsSet().has(typedEmail));
    if (alreadyExists && skipDupChk?.checked) {
      modeHint.className = "mode-preview-pill mode-blank";
      modeHint.textContent = `Email ${typedEmail} sudah ada di profil ChromeBox — akan otomatis di-skip`;
      submitBtn.textContent = "Cek & Skip jika Ada";
      return;
    }
    modeHint.className = `mode-preview-pill ${info.cls}`;
    modeHint.textContent = info.text;
    submitBtn.textContent = info.btnLabel;
  };

  accInput.addEventListener("input", updatePreview);
  folderInput.addEventListener("input", updatePreview);
  skipDupChk?.addEventListener("change", updatePreview);

  const submitNewProfile = async (createGmail = false) => {
    const folderName = folderInput.value.trim();
    const accountInput = accInput.value.trim();
    const useProxy = Boolean(useProxyChk.checked);
    const proxyOverride = useProxy ? proxyOverrideInput.value.trim() : "";

    if (useProxy && !proxyOverride && !isProxyConfigured()) {
      const msg =
        state.proxyConfig?.source === "flashproxy_api"
          ? "API Key & Plan FlashProxy belum diatur di Pengaturan → Proxy"
          : "Daftar proxy di Pengaturan masih kosong. Isi daftar proxy atau pilih FlashProxy API.";
      showToast(msg, "error");
      openSettingsModal("proxy");
      return;
    }

    submitBtn.disabled = true;
    createGmailBtn.disabled = true;
    if (useProxy && !proxyOverride && state.proxyConfig?.source === "flashproxy_api") {
      showToast("Meng-generate proxy dari FlashProxy API...", "info");
    }
    try {
      const res = await invoke("create_new_chrome_profile", {
        folderName: folderName || null,
        accountInput: createGmail ? null : accountInput || null,
        useProxy,
        proxyOverride: proxyOverride || null,
        createGmail,
        skipIfExists: Boolean(skipDupChk?.checked),
      });
      closeModal();
      const proxySuffix = res?.proxyLabel ? ` [Proxy: ${res.proxyLabel}]` : "";
      if (res && res.mode === "skipped_duplicate") {
        showToast(`Auto-skip: ${res.email} sudah ada di profil ${res.directory}`, "info");
      } else if (res && res.mode === "create_gmail") {
        showToast(`Profil "${res.directory}" dibuka ke halaman Daftar Gmail${proxySuffix}`, "success");
        await loadDashboard(false);
      } else if (res && res.mode === "auto_login") {
        showToast(`Profil "${res.directory}" dibuat — memulai auto-login Gmail (${res.email})${proxySuffix}...`, "success");
        await loadDashboard(false);
      } else if (res && res.mode === "email_only") {
        showToast(`Profil "${res.directory}" (${res.email}) dibuka di Chrome${proxySuffix}`, "success");
        setTimeout(() => loadDashboard(false), 1800);
      } else {
        const dir = typeof res === "string" ? res : res?.directory || "";
        showToast(`Profil "${dir}" dibuka di Chrome${proxySuffix}`, "success");
        setTimeout(() => loadDashboard(false), 1800);
      }
    } catch (err) {
      submitBtn.disabled = false;
      createGmailBtn.disabled = false;
      showToast(String(err), "error");
    }
  };

  createGmailBtn.addEventListener("click", () => submitNewProfile(true));
  formSingle.addEventListener("submit", (e) => {
    e.preventDefault();
    submitNewProfile(false);
  });

  // Bulk profile wiring
  const bulkTextarea = document.getElementById("bulkAccountsTextarea");
  const bulkPreviewPill = document.getElementById("bulkPreviewPill");
  const bulkSubmitBtn = document.getElementById("btnSubmitBulkCreate");
  const bulkGroupInput = document.getElementById("bulkGroupInput");
  const bulkUseProxyChk = document.getElementById("bulkUseProxy");
  const bulkSkipExistingChk = document.getElementById("bulkSkipExisting");
  const bulkAutoSkipChk = document.getElementById("bulkAutoSkipManual");
  const bulkAutoSolveChk = document.getElementById("bulkAutoSolveCaptcha");
  const bulkAutoTagChk = document.getElementById("bulkAutoTagGroups");
  const bulkCloseChk = document.getElementById("bulkCloseOnFinish");
  const bulkDeleteFailChk = document.getElementById("bulkDeleteHardFail");

  document.getElementById("btnBulkOpenSettingsProxy")?.addEventListener("click", () => {
    openSettingsModal("proxy");
  });

  const updateBulkPreview = () => {
    const s = parseBulkPreviewStats(bulkTextarea?.value || "");
    if (bulkSubmitBtn) {
      bulkSubmitBtn.disabled = s.total === 0;
      bulkSubmitBtn.textContent = `Mulai Bulk (${s.total} Akun)`;
    }
    if (!bulkPreviewPill) return;
    if (s.total === 0) {
      bulkPreviewPill.className = "mode-preview-pill mode-blank";
      bulkPreviewPill.textContent =
        s.invalid > 0
          ? `0 akun valid (${s.invalid} baris tidak dikenali)`
          : "0 akun siap diproses (proses antrean 1-per-1)";
      return;
    }
    const parts = [];
    if (s.withTotp) parts.push(`${s.withTotp} Auto-Login + 2FA`);
    if (s.noTotp) parts.push(`${s.noTotp} Auto-Login tanpa 2FA`);
    if (s.emailOnly) parts.push(`${s.emailOnly} Email saja`);
    if (bulkSkipExistingChk?.checked && s.existingCount) {
      parts.push(`${s.existingCount} sudah ada (auto-skip)`);
    }
    if (s.duplicates) parts.push(`${s.duplicates} duplikat dilewati`);
    if (s.invalid) parts.push(`${s.invalid} baris tidak valid`);
    bulkPreviewPill.className = `mode-preview-pill ${s.withTotp ? "mode-auto-totp" : "mode-auto"}`;
    bulkPreviewPill.textContent = `${s.total} akun siap: ${parts.join(" • ")}`;
  };

  bulkTextarea?.addEventListener("input", updateBulkPreview);
  bulkSkipExistingChk?.addEventListener("change", updateBulkPreview);
  updateBulkPreview();

  formBulk?.addEventListener("submit", async (e) => {
    e.preventDefault();
    const useProxy = Boolean(bulkUseProxyChk?.checked);
    if (useProxy && !isProxyConfigured()) {
      const msg =
        state.proxyConfig?.source === "flashproxy_api"
          ? "API Key & Plan FlashProxy belum diatur di Pengaturan → Proxy"
          : "Daftar proxy di Pengaturan masih kosong. Isi daftar proxy atau pilih FlashProxy API.";
      showToast(msg, "error");
      openSettingsModal("proxy");
      return;
    }
    bulkSubmitBtn.disabled = true;
    try {
      const snap = await invoke("start_bulk_create_profiles", {
        options: {
          rawLines: bulkTextarea.value,
          group: bulkGroupInput?.value.trim() || "",
          useProxy,
          skipExistingEmails: Boolean(bulkSkipExistingChk?.checked),
          autoSkipManual: Boolean(bulkAutoSkipChk?.checked),
          autoSolveCaptcha: Boolean(bulkAutoSolveChk?.checked),
          closeWindowOnFinish: Boolean(bulkCloseChk?.checked),
          autoTagGroups: Boolean(bulkAutoTagChk?.checked),
          deleteOnHardFail: Boolean(bulkDeleteFailChk?.checked),
          delayBetweenSecs: 2,
        },
      });
      state.bulkCreate = snap;
      closeModal();
      renderBulkCreateBar();
      showToast(`Bulk dimulai: ${snap.total} akun diproses 1-per-1`, "success");
    } catch (err) {
      updateBulkPreview();
      showToast(String(err), "error");
    }
  });
}

function openSettingsModal(initialTab = "general") {
  let activeTab =
    initialTab === "proxy"
      ? "proxy"
      : initialTab === "mail"
      ? "mail"
      : initialTab === "otpcepat"
      ? "otpcepat"
      : initialTab === "captcha"
      ? "captcha"
      : "general";
  const cfg = state.proxyConfig || {};
  const otpCfg = state.otpcepatConfig || {};
  const captchaCfg = state.captchaConfig || {};
  let otpServiceTier = otpCfg.serviceTier === "regular" ? "regular" : "promo";
  let otpCountries = [...(state.otpCache?.countries || [])];
  let otpCurrentServices =
    otpServiceTier === "promo"
      ? [...(state.otpCache?.specialServices || [])]
      : [...(state.otpCache?.servicesByCountry?.[otpCfg.countryId] || [])];
  let otpSelectedCountryId = otpCfg.countryId || (otpServiceTier === "promo" ? "6" : "");
  let otpSelectedCountryName =
    otpCfg.countryName || (otpServiceTier === "promo" ? "Indonesia — Wakanda (Indo)" : "");
  let otpSelectedServiceId = otpCfg.serviceId || "";
  let otpSelectedServiceName = otpCfg.serviceName || "";
  let otpSelectedOperator = otpCfg.operatorId || "random";
  let activeSource = cfg.source === "flashproxy_api" ? "flashproxy_api" : "list";
  const initialPoolText = (cfg.pool || []).join("\n");
  const initialPoolCount = (cfg.pool || []).length;
  let currentOverview = state.fpCache?.overview || null;

  const formatBytesGb = (bytes) => {
    if (!bytes || bytes <= 0) return "0 GB";
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  };

  const renderFpOverviewHtml = () => {
    if (!currentOverview) return "";
    const plans = currentOverview.plans || [];
    return `<div class="fp-stats-row">
      <span>Saldo: <strong style="color:#4ade80;">$${Number(currentOverview.balanceUsd || 0).toFixed(2)} ${esc(currentOverview.currency || "USD")}</strong></span>
      <span>Plan aktif: <strong>${plans.length}</strong></span>
      ${currentOverview.permissions?.length ? `<span>Izin: <code>${esc(currentOverview.permissions.join(", "))}</code></span>` : ""}
    </div>`;
  };

  const renderPlanOptionsHtml = (selectedPlanId) => {
    const plans = currentOverview?.plans || [];
    if (plans.length > 0) {
      return plans
        .map((pl) => {
          const usage = pl.maxBytes > 0 ? ` (${formatBytesGb(pl.usedBytes)} / ${formatBytesGb(pl.maxBytes)})` : "";
          return `<option value="${esc(pl.planId)}" ${pl.planId === selectedPlanId ? "selected" : ""}>${esc(pl.name || pl.product)} — ${esc(pl.planId)}${esc(usage)}</option>`;
        })
        .join("");
    }
    return `<option value="${esc(selectedPlanId || "")}">${selectedPlanId ? esc(selectedPlanId) : "-- Klik Hubungkan untuk memuat plan --"}</option>`;
  };

  const renderCountryControlHtml = (selectedPlanId, selectedCountry) => {
    const locObj = selectedPlanId ? state.fpCache.locationsByPlan[selectedPlanId] : null;
    const countries = locObj?.countries || [];
    if (countries.length > 0) {
      return `<select id="fpCountryInput" class="select-control" style="width:100%;height:34px;">
        <option value="">Any Country (Semua)</option>
        ${countries
          .map((c) => `<option value="${esc(c.code)}" ${selectedCountry === c.code ? "selected" : ""}>${esc(c.code)} — ${esc(c.name)}</option>`)
          .join("")}
      </select>`;
    }
    return `<input type="text" id="fpCountryInput" value="${esc(selectedCountry || "")}" placeholder="Kosong = Any, atau ID / US / SG" />`;
  };

  const selectedPlanInit = cfg.flashproxyPlanId || currentOverview?.plans?.[0]?.planId || "";

  openModal(`
    <div class="modal-header">
      <h2>Pengaturan ChromeBox</h2>
      <button class="icon-btn-sm" data-close-modal>${ICONS.close}</button>
    </div>
    <div class="modal-tabs">
      <button type="button" class="modal-tab-btn ${activeTab === "general" ? "active" : ""}" data-settings-tab="general">
        ${ICONS.settings}<span>Umum</span>
      </button>
      <button type="button" class="modal-tab-btn ${activeTab === "proxy" ? "active" : ""}" data-settings-tab="proxy">
        ${ICONS.globe}<span>Proxy &amp; API</span>
      </button>
      <button type="button" class="modal-tab-btn ${activeTab === "mail" ? "active" : ""}" data-settings-tab="mail">
        ${ICONS.forward}<span>Mail API</span>
      </button>
      <button type="button" class="modal-tab-btn ${activeTab === "otpcepat" ? "active" : ""}" data-settings-tab="otpcepat">
        ${ICONS.smartphone}<span>SMS OTP</span>
      </button>
      <button type="button" class="modal-tab-btn ${activeTab === "captcha" ? "active" : ""}" data-settings-tab="captcha">
        ${ICONS.zap}<span>reCAPTCHA</span>
      </button>
    </div>
    <form id="formSettings">
      <div class="modal-body">
        <div id="settingsTabGeneral" class="${activeTab === "general" ? "" : "hidden"}" style="display:flex;flex-direction:column;gap:12px;">
          <label class="checkbox-row">
            <input type="checkbox" name="minimizeOnLaunch" ${state.settings.minimizeOnLaunch ? "checked" : ""} />
            <span>Minimize panel otomatis setelah klik buka profil</span>
          </label>
          <label class="checkbox-row">
            <input type="checkbox" name="splitMultiAccounts" ${state.settings.splitMultiAccounts ? "checked" : ""} />
            <span>Mode Pisah per Akun (tampilkan 1 kartu per akun Google pada profil multi-akun)</span>
          </label>
          <label class="checkbox-row">
            <input type="checkbox" name="autoSubmitAppeal" ${state.settings.autoSubmitAppeal !== false ? "checked" : ""} />
            <span>Auto centang ToS &amp; klik Submit Appeal saat scan menemukan akun suspend</span>
          </label>
          <label class="checkbox-row">
            <input type="checkbox" name="autoCheckUpdates" ${state.settings.autoCheckUpdates !== false ? "checked" : ""} />
            <span>Cek pembaruan otomatis dari GitHub saat ChromeBox dibuka</span>
          </label>
          <div class="form-field">
            <label>Default Thread Scan Antigravity (1 - 5)</label>
            <input type="text" name="scanThreads" value="${esc(state.settings.scanThreads || 3)}" />
          </div>
          <div class="form-field">
            <label>Path chrome.exe (opsional, kosongkan = deteksi otomatis)</label>
            <input type="text" name="chromeExeOverride" value="${esc(state.settings.chromeExeOverride)}" placeholder="${esc(state.chromeExe || "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe")}" />
            <span class="form-hint">Terdeteksi: ${esc(state.chromeExe || "Tidak ditemukan")}</span>
          </div>
          <div class="form-field">
            <label>Folder User Data Chrome (opsional, kosongkan = bawaan Windows)</label>
            <input type="text" name="userDataDirOverride" value="${esc(state.settings.userDataDirOverride)}" placeholder="${esc(state.userDataDir || "%LOCALAPPDATA%\\Google\\Chrome\\User Data")}" />
            <span class="form-hint">Terdeteksi: ${esc(state.userDataDir || "Tidak ditemukan")}</span>
          </div>
        </div>

        <div id="settingsTabProxy" class="${activeTab === "proxy" ? "" : "hidden"}" style="display:flex;flex-direction:column;gap:12px;">
          <div class="form-field">
            <label>Sumber Proxy saat ikon dunia diklik / buat profil pakai proxy</label>
            <div class="proxy-source-cards">
              <label class="proxy-source-card ${activeSource === "list" ? "selected" : ""}">
                <input type="radio" name="proxySourceMode" value="list" ${activeSource === "list" ? "checked" : ""} />
                <div>
                  <strong>Daftar Proxy (List)</strong>
                  <div class="form-hint">Ambil bergiliran dari daftar proxy manual</div>
                </div>
              </label>
              <label class="proxy-source-card ${activeSource === "flashproxy_api" ? "selected" : ""}">
                <input type="radio" name="proxySourceMode" value="flashproxy_api" ${activeSource === "flashproxy_api" ? "checked" : ""} />
                <div>
                  <strong>FlashProxy API (Auto-Generate)</strong>
                  <div class="form-hint">Generate otomatis via API saat ikon dunia dinyalakan</div>
                </div>
              </label>
            </div>
          </div>

          <div id="proxySourceListPanel" class="${activeSource === "list" ? "" : "hidden"}" style="display:flex;flex-direction:column;gap:8px;">
            <div class="form-field">
              <div style="display:flex;justify-content:space-between;align-items:center;">
                <label>Daftar Proxy List (<span id="proxyLineCountLbl">${initialPoolCount}</span> baris)</label>
                <div style="display:flex;gap:6px;">
                  <button type="button" class="mini-pill-btn gray" id="btnPoolDedupe">Hapus Duplikat</button>
                  <button type="button" class="mini-pill-btn gray" id="btnPoolClear">Kosongkan</button>
                  <button type="button" class="mini-pill-btn green" id="btnTestPoolProxy">Tes Baris #1</button>
                </div>
              </div>
              <textarea
                id="proxyPoolTextarea"
                class="proxy-textarea"
                rows="6"
                spellcheck="false"
                placeholder="Paste 1 proxy per baris dalam format apa saja:&#10;host:port:username:password&#10;username:password@host:port&#10;http://user:pass@host:port&#10;socks5://user:pass@host:port&#10;host:port"
              >${esc(initialPoolText)}</textarea>
              <span class="form-hint">Mendukung semua format (<code>host:port:user:pass</code>, <code>user:pass@host:port</code>, <code>http://</code>, <code>https://</code>, <code>socks5://</code>, <code>host:port</code>).</span>
            </div>
            <div id="proxyPoolTestBox" class="proxy-test-box hidden"></div>
          </div>

          <div id="proxySourceApiPanel" class="${activeSource === "flashproxy_api" ? "" : "hidden"}" style="display:flex;flex-direction:column;gap:10px;">
            <div class="form-field">
              <label>FlashProxy API Key (<code>fpk_live_...</code>)</label>
              <div style="display:flex;gap:6px;">
                <input
                  type="password"
                  id="fpApiKeyInput"
                  value="${esc(cfg.flashproxyApiKey || "")}"
                  autocomplete="off"
                  spellcheck="false"
                  placeholder="fpk_live_..."
                  style="flex:1;"
                />
                <button type="button" class="btn-secondary" id="btnFpToggleKey">Lihat</button>
                <button type="button" class="btn-primary" id="btnFpConnect">Hubungkan</button>
              </div>
              <span class="form-hint">Saat ikon dunia (Biru → Hijau) diklik pada kartu profil, ChromeBox otomatis memanggil API untuk generate 1 proxy baru.</span>
            </div>

            <div id="fpOverviewBox" class="fp-overview-box ${currentOverview ? "" : "hidden"}">${renderFpOverviewHtml()}</div>

            <div class="flashproxy-grid">
              <div class="form-field">
                <label>Plan Aktif</label>
                <select id="fpPlanSelect" class="select-control" style="width:100%;height:34px;">${renderPlanOptionsHtml(selectedPlanInit)}</select>
              </div>
              <div class="form-field">
                <label>Negara (Country)</label>
                <div id="fpCountryWrap">${renderCountryControlHtml(selectedPlanInit, cfg.flashproxyCountry || "")}</div>
              </div>
              <div class="form-field">
                <label>Protokol</label>
                <select id="fpProtocolSelect" class="select-control" style="width:100%;height:34px;">
                  <option value="http" ${cfg.flashproxyProtocol !== "socks5" ? "selected" : ""}>HTTP</option>
                  <option value="socks5" ${cfg.flashproxyProtocol === "socks5" ? "selected" : ""}>SOCKS5</option>
                </select>
              </div>
              <div class="form-field">
                <label>Tipe Session</label>
                <select id="fpSessionSelect" class="select-control" style="width:100%;height:34px;">
                  <option value="rotating" ${cfg.flashproxySession !== "sticky" ? "selected" : ""}>Rotating</option>
                  <option value="sticky" ${cfg.flashproxySession === "sticky" ? "selected" : ""}>Sticky</option>
                </select>
              </div>
              <div class="form-field">
                <label>Durasi Sticky (menit)</label>
                <input type="text" id="fpStickyMinInput" value="${esc(cfg.flashproxyStickyMinutes || 30)}" ${cfg.flashproxySession === "sticky" ? "" : "disabled"} />
              </div>
              <div class="form-field" style="justify-content:flex-end;">
                <button type="button" class="btn-secondary" id="btnFpTestAutoGen" style="height:34px;">${ICONS.zap}<span>Tes Generate &amp; Cek IP</span></button>
              </div>
            </div>
            <div id="fpApiTestBox" class="proxy-test-box hidden"></div>
          </div>

          <label class="checkbox-row">
            <input type="checkbox" id="proxyDefaultEnabledChk" ${cfg.defaultEnabled ? "checked" : ""} />
            <span>Otomatis centang "Gunakan Proxy" saat membuat profil baru</span>
          </label>
        </div>

        <div id="settingsTabMail" class="${activeTab === "mail" ? "" : "hidden"}" style="display:flex;flex-direction:column;gap:12px;">
          <div class="form-field">
            <label>Base URL Mail API</label>
            <input type="text" id="mailBaseUrlInput" value="${esc(state.mailApiConfig?.baseUrl || "https://mail.devcurl.me")}" placeholder="https://mail.devcurl.me" />
            <span class="form-hint">Server Tempmail untuk auto-ambil OTP &amp; link verifikasi Gmail Forwarding.</span>
          </div>
          <div class="form-field">
            <label>Admin API Key (<code>cm_...</code>, opsional — disimpan lokal saja)</label>
            <div style="display:flex;gap:6px;">
              <input type="password" id="mailApiKeyInput" value="${esc(state.mailApiConfig?.apiKey || "")}" autocomplete="off" spellcheck="false" placeholder="cm_..." style="flex:1;" />
              <button type="button" class="btn-secondary" id="btnMailToggleKey">Lihat</button>
              <button type="button" class="btn-primary" id="btnMailTestDomains">Tes Domain</button>
            </div>
            <span class="form-hint">Dipakai untuk endpoint admin seperti share inbox agar permanen (tidak expired 24 jam).</span>
          </div>
          <div class="form-field">
            <label>Default Email Tujuan Forward (opsional)</label>
            <input type="email" id="mailDefaultTargetInput" value="${esc(state.mailApiConfig?.defaultTargetEmail || "")}" placeholder="Contoh: ryandiaz@dropdeck.biz.id" />
          </div>
          <div id="mailTestBox" class="proxy-test-box hidden"></div>
        </div>

        <div id="settingsTabOtpCepat" class="${activeTab === "otpcepat" ? "" : "hidden"}" style="display:flex;flex-direction:column;gap:12px;">
          <label class="checkbox-row">
            <input type="checkbox" id="otpAutoEnabledChk" ${otpCfg.autoEnabled ? "checked" : ""} />
            <span>Aktifkan Auto-Verif SMS via <strong>otpcepat.org</strong> saat Google meminta nomor HP baru</span>
          </label>
          <div class="form-field">
            <label for="otpApiKeyInput">API Key OTPCepat (disimpan lokal di PC Anda)</label>
            <div style="display:flex;gap:6px;">
              <input type="password" id="otpApiKeyInput" value="${esc(otpCfg.apiKey || "")}" autocomplete="off" spellcheck="false" placeholder="Tempel API Key dari otpcepat.org/api_docs" style="flex:1;" />
              <button type="button" class="btn-secondary" id="btnOtpToggleKey">Lihat</button>
              <button type="button" class="btn-primary" id="btnOtpConnect">Cek Saldo &amp; Negara</button>
            </div>
            <span class="form-hint">API Key tidak pernah diunggah ke GitHub maupun dicatat di Live Logs.</span>
          </div>
          <div id="otpConnectBox" class="proxy-test-box ${state.otpCache?.profile ? "ok" : "hidden"}">
            ${state.otpCache?.profile ? `<strong>Terhubung!</strong> ${esc(state.otpCache.profile.email)} • Saldo: <strong>${esc(state.otpCache.profile.saldo)}</strong>` : ""}
          </div>
          <div class="form-field">
            <label>Mode Harga OTPCepat</label>
            <div class="proxy-source-cards">
              <label class="proxy-source-card ${otpServiceTier === "promo" ? "selected" : ""}">
                <input type="radio" name="otpTierMode" value="promo" ${otpServiceTier === "promo" ? "checked" : ""} />
                <div>
                  <strong>Harga Promo (Special)</strong>
                  <div class="form-hint">Indonesia lebih murah (mis. Gmail Rp 1.250)</div>
                </div>
              </label>
              <label class="proxy-source-card ${otpServiceTier === "regular" ? "selected" : ""}">
                <input type="radio" name="otpTierMode" value="regular" ${otpServiceTier === "regular" ? "checked" : ""} />
                <div>
                  <strong>Prioritas / Reguler</strong>
                  <div class="form-hint">Semua negara (Indo = Wakanda / ID 6)</div>
                </div>
              </label>
            </div>
          </div>
          <div class="flashproxy-grid">
            <div class="form-field">
              <label for="otpCountrySelect">Negara</label>
              <select id="otpCountrySelect" class="select-control" style="width:100%;height:34px;" ${otpServiceTier === "promo" ? "disabled" : ""}>
                ${
                  otpServiceTier === "promo"
                    ? `<option value="6" data-name="Indonesia — Wakanda (Indo)" selected>Indonesia — Wakanda (Indo) (Promo)</option>`
                    : otpCountries.length > 0
                    ? otpCountries
                        .map(
                          (c) =>
                            `<option value="${esc(c.countryId)}" data-name="${esc(formatOtpCountryLabel(c))}" ${c.countryId === otpSelectedCountryId ? "selected" : ""}>${esc(formatOtpCountryLabel(c))}</option>`
                        )
                        .join("")
                    : `<option value="${esc(otpSelectedCountryId)}" data-name="${esc(otpSelectedCountryName)}">${otpSelectedCountryId ? esc(otpSelectedCountryName || `ID ${otpSelectedCountryId}`) : "-- Klik Cek Saldo & Negara --"}</option>`
                }
              </select>
            </div>
            <div class="form-field">
              <label for="otpOperatorSelect">Operator</label>
              <select id="otpOperatorSelect" class="select-control" style="width:100%;height:34px;">
                <option value="${esc(otpSelectedOperator)}">${esc(otpSelectedOperator)}</option>
              </select>
            </div>
          </div>
          <div class="form-field">
            <label for="otpServiceSearchInput">Cari &amp; Pilih Layanan (mis. Gmail/Youtube Special)</label>
            <input type="text" id="otpServiceSearchInput" autocomplete="off" spellcheck="false" placeholder="Ketik untuk filter: gmail, google, wa, meta..." />
            <select id="otpServiceSelect" class="select-control" style="width:100%;height:34px;">
              <option value="${esc(otpSelectedServiceId)}" data-name="${esc(otpSelectedServiceName)}">${otpSelectedServiceId ? esc(otpSelectedServiceName || `ID ${otpSelectedServiceId}`) : "-- Klik Cek Saldo & Negara --"}</option>
            </select>
          </div>
          <span class="form-hint">Catatan: OTPCepat memesan <strong>nomor virtual baru</strong>. Jika Google langsung mengirim SMS ke nomor lama yang sudah tertaut di akun, ChromeBox tidak akan memasukkan kode 2FA — akan mencoba <code>Try another way</code> dulu atau menandai manual/skip.</span>
        </div>

        <div id="settingsTabCaptcha" class="${activeTab === "captcha" ? "" : "hidden"}" style="display:flex;flex-direction:column;gap:12px;">
          <label class="checkbox-row">
            <input type="checkbox" id="captchaAutoSolveChk" ${captchaCfg.autoSolve !== false ? "checked" : ""} />
            <span>Auto-solve reCAPTCHA saat auto-login (centang checkbox + audio challenge via Deepgram)</span>
          </label>
          <div class="form-field">
            <label for="captchaDeepgramKeyInput">Deepgram API Key (opsional — kosongkan = pakai key cadangan / <code>D:\\survey\\settings.json</code>)</label>
            <div style="display:flex;gap:6px;">
              <input type="password" id="captchaDeepgramKeyInput" value="${esc(captchaCfg.deepgramApiKey || "")}" autocomplete="off" spellcheck="false" placeholder="Tempel API Key Deepgram (model nova-2)" style="flex:1;" />
              <button type="button" class="btn-secondary" id="btnCaptchaToggleKey">Lihat</button>
            </div>
            <span class="form-hint">Dipakai untuk transkripsi audio tantangan reCAPTCHA. Key tidak pernah diunggah ke GitHub maupun dicatat di Live Logs.</span>
          </div>
        </div>
      </div>
      <div class="modal-footer modal-footer-split">
        <button type="button" class="btn-secondary" id="btnSettingsCheckUpdate">Cek Update Sekarang</button>
        <div style="display:flex;gap:8px;">
          <button type="button" class="btn-secondary" data-close-modal>Batal</button>
          <button type="submit" class="btn-primary">Simpan Pengaturan</button>
        </div>
      </div>
    </form>
  `);

  const syncModalWidth = () => {
    el.modalDialog.classList.toggle("modal-dialog-wide", activeTab === "proxy" || activeTab === "otpcepat");
  };
  syncModalWidth();

  const tabGeneralEl = document.getElementById("settingsTabGeneral");
  const tabProxyEl = document.getElementById("settingsTabProxy");
  const tabMailEl = document.getElementById("settingsTabMail");
  const tabOtpEl = document.getElementById("settingsTabOtpCepat");
  const tabCaptchaEl = document.getElementById("settingsTabCaptcha");
  document.querySelectorAll("[data-settings-tab]").forEach((btn) => {
    btn.addEventListener("click", () => {
      activeTab = btn.getAttribute("data-settings-tab");
      document.querySelectorAll("[data-settings-tab]").forEach((b) => {
        b.classList.toggle("active", b.getAttribute("data-settings-tab") === activeTab);
      });
      tabGeneralEl.classList.toggle("hidden", activeTab !== "general");
      tabProxyEl.classList.toggle("hidden", activeTab !== "proxy");
      tabMailEl?.classList.toggle("hidden", activeTab !== "mail");
      tabOtpEl?.classList.toggle("hidden", activeTab !== "otpcepat");
      tabCaptchaEl?.classList.toggle("hidden", activeTab !== "captcha");
      syncModalWidth();
    });
  });

  document.getElementById("btnCaptchaToggleKey")?.addEventListener("click", () => {
    const inp = document.getElementById("captchaDeepgramKeyInput");
    if (!inp) return;
    inp.type = inp.type === "password" ? "text" : "password";
  });

  const otpCountrySel = document.getElementById("otpCountrySelect");
  const otpServiceSel = document.getElementById("otpServiceSelect");
  const otpServiceSearchInp = document.getElementById("otpServiceSearchInput");
  const otpOpSel = document.getElementById("otpOperatorSelect");

  const renderOtpServiceOptions = (list, filterText = "") => {
    if (!otpServiceSel) return;
    const q = String(filterText || "").trim().toLowerCase();
    const filtered = q
      ? (list || []).filter(
          (s) =>
            String(s.serviceName || "").toLowerCase().includes(q) ||
            String(s.serviceId || "").includes(q)
        )
      : list || [];
    if (filtered.length === 0) {
      otpServiceSel.innerHTML = `<option value="">-- Tidak ada layanan cocok --</option>`;
      return;
    }
    const preferred =
      filtered.find((s) => s.serviceId === otpSelectedServiceId) ||
      filtered.find((s) => /gmail\/youtube\s*special/i.test(s.serviceName)) ||
      filtered.find((s) => /gmail|google|youtube/i.test(s.serviceName)) ||
      filtered[0];
    if (!q && preferred) {
      otpSelectedServiceId = preferred.serviceId;
      otpSelectedServiceName = preferred.serviceName;
    }
    otpServiceSel.innerHTML = filtered
      .map(
        (s) =>
          `<option value="${esc(s.serviceId)}" data-name="${esc(s.serviceName)}" ${s.serviceId === otpSelectedServiceId ? "selected" : ""}>${esc(s.serviceName)} — ${esc(formatIdrPrice(s.price))} (ID ${esc(s.serviceId)})</option>`
      )
      .join("");
    if (otpServiceSel.selectedIndex >= 0) {
      const opt = otpServiceSel.options[otpServiceSel.selectedIndex];
      if (opt && opt.value) {
        otpSelectedServiceId = opt.value;
        otpSelectedServiceName = opt.getAttribute("data-name") || otpSelectedServiceName;
      }
    }
  };

  const renderOtpCountryOptions = () => {
    if (!otpCountrySel) return;
    if (otpServiceTier === "promo") {
      otpCountrySel.disabled = true;
      otpCountrySel.innerHTML = `<option value="6" data-name="Indonesia — Wakanda (Indo)" selected>Indonesia — Wakanda (Indo) (Promo)</option>`;
      otpSelectedCountryId = "6";
      otpSelectedCountryName = "Indonesia — Wakanda (Indo)";
      return;
    }
    otpCountrySel.disabled = false;
    if (otpCountries.length > 0) {
      const picked =
        otpCountries.find((c) => c.countryId === otpSelectedCountryId) ||
        otpCountries.find((c) => String(c.countryId) === "6" || /indo/i.test(c.countryName)) ||
        otpCountries[0];
      otpSelectedCountryId = picked.countryId;
      otpSelectedCountryName = formatOtpCountryLabel(picked);
      otpCountrySel.innerHTML = otpCountries
        .map(
          (c) =>
            `<option value="${esc(c.countryId)}" data-name="${esc(formatOtpCountryLabel(c))}" ${c.countryId === otpSelectedCountryId ? "selected" : ""}>${esc(formatOtpCountryLabel(c))}</option>`
        )
        .join("");
    }
  };

  const renderOtpOperatorOptions = (ops) => {
    if (!otpOpSel || !Array.isArray(ops)) return;
    if (!ops.includes(otpSelectedOperator)) {
      otpSelectedOperator = ops.includes("random") ? "random" : ops[0] || "random";
    }
    otpOpSel.innerHTML = ops
      .map(
        (op) => `<option value="${esc(op)}" ${op === otpSelectedOperator ? "selected" : ""}>${esc(op)}</option>`
      )
      .join("");
  };

  const loadOtpTierData = async (apiKey) => {
    if (!apiKey) return;
    try {
      if (otpServiceTier === "promo") {
        otpSelectedCountryId = "6";
        otpSelectedCountryName = "Indonesia — Wakanda (Indo)";
        renderOtpCountryOptions();
        const [specialSvcs, ops] = await Promise.all([
          state.otpCache.specialServices.length > 0
            ? Promise.resolve(state.otpCache.specialServices)
            : invoke("otpcepat_list_special_services", { apiKey }),
          state.otpCache.operatorsByCountry["6"]?.length > 0
            ? Promise.resolve(state.otpCache.operatorsByCountry["6"])
            : invoke("otpcepat_list_operators", { apiKey, countryId: "6" }),
        ]);
        state.otpCache.specialServices = specialSvcs || [];
        state.otpCache.operatorsByCountry["6"] = ops || [];
        otpCurrentServices = state.otpCache.specialServices;
        otpSelectedServiceId = "";
        renderOtpServiceOptions(otpCurrentServices, otpServiceSearchInp?.value || "");
        renderOtpOperatorOptions(ops || ["random"]);
      } else {
        if (otpCountries.length === 0) {
          otpCountries = (await invoke("otpcepat_list_countries", { apiKey })) || [];
          state.otpCache.countries = otpCountries;
        }
        renderOtpCountryOptions();
        const cid = otpSelectedCountryId || "6";
        const [svcs, ops] = await Promise.all([
          state.otpCache.servicesByCountry[cid]?.length > 0
            ? Promise.resolve(state.otpCache.servicesByCountry[cid])
            : invoke("otpcepat_list_services", { apiKey, countryId: cid }),
          state.otpCache.operatorsByCountry[cid]?.length > 0
            ? Promise.resolve(state.otpCache.operatorsByCountry[cid])
            : invoke("otpcepat_list_operators", { apiKey, countryId: cid }),
        ]);
        state.otpCache.servicesByCountry[cid] = svcs || [];
        state.otpCache.operatorsByCountry[cid] = ops || [];
        otpCurrentServices = svcs || [];
        otpSelectedServiceId = "";
        renderOtpServiceOptions(otpCurrentServices, otpServiceSearchInp?.value || "");
        renderOtpOperatorOptions(ops || ["random"]);
      }
    } catch (err) {
      showToast(String(err), "error");
    }
  };

  if (otpCurrentServices.length > 0) {
    renderOtpServiceOptions(otpCurrentServices, "");
  }
  if (state.otpCache.operatorsByCountry[otpSelectedCountryId || "6"]?.length > 0) {
    renderOtpOperatorOptions(state.otpCache.operatorsByCountry[otpSelectedCountryId || "6"]);
  }

  document.querySelectorAll('input[name="otpTierMode"]').forEach((radio) => {
    radio.addEventListener("change", async () => {
      otpServiceTier = radio.value === "regular" ? "regular" : "promo";
      document.querySelectorAll('input[name="otpTierMode"]').forEach((r) => {
        r.closest(".proxy-source-card")?.classList.toggle("selected", r.checked);
      });
      renderOtpCountryOptions();
      const key = document.getElementById("otpApiKeyInput")?.value.trim() || "";
      if (key) {
        await loadOtpTierData(key);
      }
    });
  });

  otpServiceSearchInp?.addEventListener("input", () => {
    renderOtpServiceOptions(otpCurrentServices, otpServiceSearchInp.value);
  });

  document.getElementById("btnOtpToggleKey")?.addEventListener("click", (e) => {
    const inp = document.getElementById("otpApiKeyInput");
    if (!inp) return;
    const isPw = inp.type === "password";
    inp.type = isPw ? "text" : "password";
    e.currentTarget.textContent = isPw ? "Sembunyi" : "Lihat";
  });

  otpCountrySel?.addEventListener("change", async () => {
    otpSelectedCountryId = otpCountrySel.value;
    otpSelectedCountryName = otpCountrySel.options[otpCountrySel.selectedIndex]?.getAttribute("data-name") || "";
    const key = document.getElementById("otpApiKeyInput")?.value.trim() || "";
    if (!key || !otpSelectedCountryId || otpServiceTier === "promo") return;
    try {
      const [svcs, ops] = await Promise.all([
        invoke("otpcepat_list_services", { apiKey: key, countryId: otpSelectedCountryId }),
        invoke("otpcepat_list_operators", { apiKey: key, countryId: otpSelectedCountryId }),
      ]);
      state.otpCache.servicesByCountry[otpSelectedCountryId] = svcs || [];
      state.otpCache.operatorsByCountry[otpSelectedCountryId] = ops || [];
      otpCurrentServices = svcs || [];
      otpSelectedServiceId = "";
      renderOtpServiceOptions(otpCurrentServices, otpServiceSearchInp?.value || "");
      renderOtpOperatorOptions(ops || ["random"]);
    } catch (err) {
      showToast(String(err), "error");
    }
  });

  otpServiceSel?.addEventListener("change", () => {
    otpSelectedServiceId = otpServiceSel.value;
    otpSelectedServiceName = otpServiceSel.options[otpServiceSel.selectedIndex]?.getAttribute("data-name") || "";
  });

  otpOpSel?.addEventListener("change", () => {
    otpSelectedOperator = otpOpSel.value || "random";
  });

  document.getElementById("btnOtpConnect")?.addEventListener("click", async () => {
    const key = document.getElementById("otpApiKeyInput")?.value.trim() || "";
    const box = document.getElementById("otpConnectBox");
    const btn = document.getElementById("btnOtpConnect");
    if (!key) {
      showToast("Masukkan API Key OTPCepat terlebih dahulu", "error");
      return;
    }
    btn.disabled = true;
    btn.textContent = "Menghubungkan...";
    box.className = "proxy-test-box";
    box.textContent = "Mengecek saldo, negara & layanan promo OTPCepat...";
    try {
      const [profile, countries, specialSvcs] = await Promise.all([
        invoke("otpcepat_check_balance", { apiKey: key }),
        invoke("otpcepat_list_countries", { apiKey: key }),
        invoke("otpcepat_list_special_services", { apiKey: key }),
      ]);
      state.otpCache.profile = profile;
      otpCountries = countries || [];
      state.otpCache.countries = otpCountries;
      state.otpCache.specialServices = specialSvcs || [];
      box.className = "proxy-test-box ok";
      box.innerHTML = `<strong>Terhubung!</strong> ${esc(profile.email)} • Saldo: <strong>${esc(profile.saldo)}</strong> (${otpCountries.length} negara • ${state.otpCache.specialServices.length} layanan promo)`;
      await loadOtpTierData(key);
    } catch (err) {
      box.className = "proxy-test-box err";
      box.textContent = `Gagal: ${err}`;
    } finally {
      btn.disabled = false;
      btn.textContent = "Cek Saldo & Negara";
    }
  });

  document.getElementById("btnMailToggleKey")?.addEventListener("click", (e) => {
    const inp = document.getElementById("mailApiKeyInput");
    if (!inp) return;
    const isPw = inp.type === "password";
    inp.type = isPw ? "text" : "password";
    e.currentTarget.textContent = isPw ? "Sembunyi" : "Lihat";
  });

  document.getElementById("btnMailTestDomains")?.addEventListener("click", async () => {
    const baseUrl = document.getElementById("mailBaseUrlInput")?.value.trim() || "https://mail.devcurl.me";
    const box = document.getElementById("mailTestBox");
    const btn = document.getElementById("btnMailTestDomains");
    btn.disabled = true;
    btn.textContent = "Mengecek...";
    box.className = "proxy-test-box";
    box.textContent = "Menghubungi mail API & mengambil daftar domain...";
    try {
      const domains = await invoke("mail_list_domains_cmd", { baseUrl });
      box.className = "proxy-test-box ok";
      box.innerHTML = `<strong>Terhubung!</strong> ${domains.length} domain aktif: <code>${esc(domains.slice(0, 6).join(", "))}${domains.length > 6 ? ", ..." : ""}</code>`;
    } catch (err) {
      box.className = "proxy-test-box err";
      box.textContent = `Gagal: ${err}`;
    } finally {
      btn.disabled = false;
      btn.textContent = "Tes Domain";
    }
  });

  const listPanel = document.getElementById("proxySourceListPanel");
  const apiPanel = document.getElementById("proxySourceApiPanel");
  document.querySelectorAll('input[name="proxySourceMode"]').forEach((radio) => {
    radio.addEventListener("change", () => {
      activeSource = radio.value === "flashproxy_api" ? "flashproxy_api" : "list";
      document.querySelectorAll(".proxy-source-card").forEach((c) => {
        const inp = c.querySelector("input");
        c.classList.toggle("selected", Boolean(inp?.checked));
      });
      listPanel.classList.toggle("hidden", activeSource !== "list");
      apiPanel.classList.toggle("hidden", activeSource !== "flashproxy_api");
    });
  });

  const poolTextarea = document.getElementById("proxyPoolTextarea");
  const lineCountLbl = document.getElementById("proxyLineCountLbl");
  poolTextarea?.addEventListener("input", () => {
    const cnt = poolTextarea.value
      .split(/\r?\n/)
      .map((s) => s.trim())
      .filter((s) => s && !s.startsWith("#")).length;
    if (lineCountLbl) lineCountLbl.textContent = String(cnt);
  });

  document.getElementById("btnPoolDedupe")?.addEventListener("click", () => {
    const seen = new Set();
    const lines = (poolTextarea?.value || "")
      .split(/\r?\n/)
      .map((s) => s.trim())
      .filter((s) => s && !s.startsWith("#"))
      .filter((s) => {
        if (seen.has(s)) return false;
        seen.add(s);
        return true;
      });
    if (poolTextarea) {
      poolTextarea.value = lines.join("\n");
      poolTextarea.dispatchEvent(new Event("input"));
    }
    showToast(`Daftar dirapikan (${lines.length} proxy unik)`, "success");
  });

  document.getElementById("btnPoolClear")?.addEventListener("click", () => {
    if (poolTextarea) {
      poolTextarea.value = "";
      poolTextarea.dispatchEvent(new Event("input"));
    }
  });

  document.getElementById("btnTestPoolProxy")?.addEventListener("click", async () => {
    const lines = (poolTextarea?.value || "")
      .split(/\r?\n/)
      .map((s) => s.trim())
      .filter((s) => s && !s.startsWith("#"));
    if (lines.length === 0) {
      showToast("Isi minimal 1 baris proxy terlebih dahulu untuk dites", "error");
      return;
    }
    const btn = document.getElementById("btnTestPoolProxy");
    const box = document.getElementById("proxyPoolTestBox");
    btn.disabled = true;
    btn.textContent = "Mengetes...";
    box.className = "proxy-test-box";
    box.textContent = `Menguji ${maskProxyPreview(lines[0])}...`;
    try {
      const res = await invoke("test_proxy", { proxyRaw: lines[0] });
      if (res.ok) {
        const loc = [res.city, res.country || res.countryCode].filter(Boolean).join(", ");
        box.className = "proxy-test-box ok";
        box.innerHTML = `<strong>Terhubung!</strong> ${esc(res.maskedProxy)} → IP <code>${esc(res.ip)}</code>${loc ? ` (${esc(loc)})` : ""}${res.isp ? ` • ${esc(res.isp)}` : ""} • <strong>${res.latencyMs}ms</strong>`;
      } else {
        box.className = "proxy-test-box err";
        box.textContent = `Gagal (${res.maskedProxy}): ${res.error || "Tidak terhubung"}`;
      }
    } catch (err) {
      box.className = "proxy-test-box err";
      box.textContent = `Error: ${err}`;
    } finally {
      btn.disabled = false;
      btn.textContent = "Tes Baris #1";
    }
  });

  document.getElementById("btnFpToggleKey")?.addEventListener("click", () => {
    const inp = document.getElementById("fpApiKeyInput");
    const btn = document.getElementById("btnFpToggleKey");
    if (!inp || !btn) return;
    if (inp.type === "password") {
      inp.type = "text";
      btn.textContent = "Sembunyikan";
    } else {
      inp.type = "password";
      btn.textContent = "Lihat";
    }
  });

  document.getElementById("fpSessionSelect")?.addEventListener("change", (e) => {
    const stickyInp = document.getElementById("fpStickyMinInput");
    if (stickyInp) stickyInp.disabled = e.target.value !== "sticky";
  });

  const planSelectEl = document.getElementById("fpPlanSelect");
  const countryWrapEl = document.getElementById("fpCountryWrap");
  const overviewBoxEl = document.getElementById("fpOverviewBox");

  planSelectEl?.addEventListener("change", async (e) => {
    const planId = e.target.value.trim();
    const apiKey = document.getElementById("fpApiKeyInput")?.value.trim() || "";
    const curCountry = document.getElementById("fpCountryInput")?.value.trim().toUpperCase() || "";
    if (planId && apiKey && !state.fpCache.locationsByPlan[planId]) {
      try {
        const locs = await invoke("flashproxy_locations", { apiKey, planId });
        state.fpCache.locationsByPlan[planId] = locs;
      } catch {
        // Optional
      }
    }
    countryWrapEl.innerHTML = renderCountryControlHtml(planId, curCountry);
  });

  document.getElementById("btnFpConnect")?.addEventListener("click", async () => {
    const apiKey = document.getElementById("fpApiKeyInput")?.value.trim() || "";
    if (!apiKey) {
      showToast("Masukkan API Key FlashProxy terlebih dahulu", "error");
      return;
    }
    const btn = document.getElementById("btnFpConnect");
    btn.disabled = true;
    btn.textContent = "Menghubungkan...";
    try {
      const overview = await invoke("flashproxy_overview", { apiKey });
      currentOverview = overview;
      state.fpCache.overview = overview;
      overviewBoxEl.innerHTML = renderFpOverviewHtml();
      overviewBoxEl.classList.remove("hidden");

      const currentPlan = planSelectEl.value.trim();
      const chosenPlan =
        overview.plans?.some((p) => p.planId === currentPlan)
          ? currentPlan
          : overview.plans?.[0]?.planId || currentPlan;
      planSelectEl.innerHTML = renderPlanOptionsHtml(chosenPlan);
      planSelectEl.value = chosenPlan;

      const curCountry = document.getElementById("fpCountryInput")?.value.trim().toUpperCase() || "";
      if (chosenPlan) {
        try {
          const locs = await invoke("flashproxy_locations", { apiKey, planId: chosenPlan });
          state.fpCache.locationsByPlan[chosenPlan] = locs;
        } catch {
          // Optional
        }
      }
      countryWrapEl.innerHTML = renderCountryControlHtml(chosenPlan, curCountry);
      showToast(`FlashProxy terhubung! Saldo $${Number(overview.balanceUsd || 0).toFixed(2)}`, "success");
    } catch (err) {
      showToast(String(err), "error");
    } finally {
      btn.disabled = false;
      btn.textContent = "Hubungkan";
    }
  });

  document.getElementById("btnFpTestAutoGen")?.addEventListener("click", async () => {
    const apiKey = document.getElementById("fpApiKeyInput")?.value.trim() || "";
    const planId = planSelectEl?.value.trim() || "";
    if (!apiKey || !planId) {
      showToast("Isi API Key & pilih Plan FlashProxy terlebih dahulu", "error");
      return;
    }
    const country = document.getElementById("fpCountryInput")?.value.trim().toUpperCase() || "";
    const protocol = document.getElementById("fpProtocolSelect")?.value || "http";
    const session = document.getElementById("fpSessionSelect")?.value || "rotating";
    const stickyMinutes = Math.max(1, Math.min(120, Number(document.getElementById("fpStickyMinInput")?.value) || 30));
    const format = protocol === "socks5" ? "url" : "hostport";

    const btn = document.getElementById("btnFpTestAutoGen");
    const box = document.getElementById("fpApiTestBox");
    btn.disabled = true;
    btn.textContent = "Menguji...";
    box.className = "proxy-test-box";
    box.textContent = "Meng-generate 1 proxy dari FlashProxy API dan mengetes koneksi...";
    try {
      let proxies = [];
      try {
        proxies = await invoke("flashproxy_generate", {
          apiKey,
          planId,
          count: 1,
          country,
          session,
          stickyMinutes,
          protocol,
          format,
        });
      } catch (genErr) {
        proxies = await invoke("flashproxy_fixed_ips", {
          apiKey,
          planId,
          protocol,
          limit: 1,
        }).catch(() => {
          throw genErr;
        });
      }
      if (!proxies || proxies.length === 0) {
        throw new Error("FlashProxy API tidak mengembalikan proxy");
      }
      const res = await invoke("test_proxy", { proxyRaw: proxies[0] });
      if (res.ok) {
        const loc = [res.city, res.country || res.countryCode].filter(Boolean).join(", ");
        box.className = "proxy-test-box ok";
        box.innerHTML = `<strong>Auto-Generate OK!</strong> ${esc(res.maskedProxy)} → IP <code>${esc(res.ip)}</code>${loc ? ` (${esc(loc)})` : ""} • <strong>${res.latencyMs}ms</strong>`;
      } else {
        box.className = "proxy-test-box err";
        box.textContent = `Generate OK (${res.maskedProxy}), tapi tes koneksi gagal: ${res.error || "Timeout"}`;
      }
    } catch (err) {
      box.className = "proxy-test-box err";
      box.textContent = `Gagal: ${err}`;
    } finally {
      btn.disabled = false;
      btn.innerHTML = `${ICONS.zap}<span>Tes Generate &amp; Cek IP</span>`;
    }
  });

  document.getElementById("btnSettingsCheckUpdate")?.addEventListener("click", async () => {
    await checkForUpdates(true);
  });

  document.getElementById("formSettings").addEventListener("submit", async (e) => {
    e.preventDefault();
    const fd = new FormData(e.target);
    const parsedThreads = Math.min(5, Math.max(1, Number(fd.get("scanThreads")) || 3));
    const updatedSettings = {
      ...state.settings,
      minimizeOnLaunch: fd.get("minimizeOnLaunch") === "on",
      splitMultiAccounts: fd.get("splitMultiAccounts") === "on",
      autoSubmitAppeal: fd.get("autoSubmitAppeal") === "on",
      autoCheckUpdates: fd.get("autoCheckUpdates") === "on",
      scanThreads: parsedThreads,
      chromeExeOverride: String(fd.get("chromeExeOverride") || "").trim(),
      userDataDirOverride: String(fd.get("userDataDirOverride") || "").trim(),
    };

    const poolLines = (poolTextarea?.value || "")
      .split(/\r?\n/)
      .map((s) => s.trim())
      .filter((s) => s && !s.startsWith("#"));
    const updatedProxyConfig = {
      ...state.proxyConfig,
      source: activeSource,
      defaultEnabled: Boolean(document.getElementById("proxyDefaultEnabledChk")?.checked),
      pool: poolLines,
      flashproxyApiKey: document.getElementById("fpApiKeyInput")?.value.trim() || "",
      flashproxyPlanId: planSelectEl?.value.trim() || "",
      flashproxyCountry: document.getElementById("fpCountryInput")?.value.trim().toUpperCase() || "",
      flashproxyProtocol: document.getElementById("fpProtocolSelect")?.value || "http",
      flashproxySession: document.getElementById("fpSessionSelect")?.value || "rotating",
      flashproxyStickyMinutes: Math.max(1, Math.min(120, Number(document.getElementById("fpStickyMinInput")?.value) || 30)),
    };

    const updatedMailApiConfig = {
      baseUrl: document.getElementById("mailBaseUrlInput")?.value.trim() || "https://mail.devcurl.me",
      apiKey: document.getElementById("mailApiKeyInput")?.value.trim() || "",
      defaultTargetEmail: document.getElementById("mailDefaultTargetInput")?.value.trim() || "",
    };

    const updatedOtpCepatConfig = {
      autoEnabled: Boolean(document.getElementById("otpAutoEnabledChk")?.checked),
      apiKey: document.getElementById("otpApiKeyInput")?.value.trim() || "",
      serviceTier: otpServiceTier,
      countryId: otpServiceTier === "promo" ? "6" : otpCountrySel?.value.trim() || otpSelectedCountryId || "",
      countryName:
        otpServiceTier === "promo"
          ? "Indonesia — Wakanda (Indo)"
          : otpCountrySel?.options[otpCountrySel.selectedIndex]?.getAttribute("data-name") ||
            otpSelectedCountryName ||
            "",
      serviceId: otpServiceSel?.value.trim() || otpSelectedServiceId || "",
      serviceName:
        otpServiceSel?.options[otpServiceSel.selectedIndex]?.getAttribute("data-name") ||
        otpSelectedServiceName ||
        "",
      operatorId: otpOpSel?.value.trim() || otpSelectedOperator || "random",
    };

    try {
      const updatedCaptchaConfig = {
        autoSolve: Boolean(document.getElementById("captchaAutoSolveChk")?.checked),
        deepgramApiKey: document.getElementById("captchaDeepgramKeyInput")?.value.trim() || "",
      };
      const savedProxy = await invoke("save_proxy_config", { config: updatedProxyConfig });
      const savedMail = await invoke("save_mail_api_config", { config: updatedMailApiConfig });
      const savedOtp = await invoke("save_otpcepat_config", { config: updatedOtpCepatConfig });
      const savedCaptcha = await invoke("save_captcha_config", { config: updatedCaptchaConfig });
      await invoke("update_settings", { settings: updatedSettings });
      state.proxyConfig = { ...state.proxyConfig, ...savedProxy };
      state.mailApiConfig = { ...state.mailApiConfig, ...savedMail };
      state.otpcepatConfig = { ...state.otpcepatConfig, ...savedOtp };
      state.captchaConfig = { ...state.captchaConfig, ...savedCaptcha };
      state.avatars.clear();
      closeModal();
      showToast("Pengaturan ChromeBox, Proxy, Mail & SMS OTP disimpan", "success");
      await loadDashboard(false);
    } catch (err) {
      showToast(String(err), "error");
    }
  });
}

async function persistSettingsPatch(patch) {
  state.settings = { ...state.settings, ...patch };
  try {
    await invoke("update_settings", { settings: state.settings });
  } catch {
    // Non-fatal
  }
}

function formatBytesMb(bytes) {
  if (!bytes || bytes <= 0) return "";
  return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
}

function syncSidebarCollapsed() {
  const collapsed = Boolean(state.settings.sidebarCollapsed);
  if (el.appShell) {
    el.appShell.classList.toggle("sidebar-collapsed", collapsed);
  }
  if (el.btnToggleSidebar) {
    el.btnToggleSidebar.classList.toggle("active", collapsed);
    el.btnToggleSidebar.title = collapsed ? "Lebarkan Sidebar" : "Ciutkan ke Mode Ikon";
  }
}

async function toggleSidebar() {
  const next = !state.settings.sidebarCollapsed;
  await persistSettingsPatch({ sidebarCollapsed: next });
  syncSidebarCollapsed();
}

function renderUpdateBar() {
  if (!el.updateBar || !el.btnCheckUpdate) return;
  const info = state.updateInfo;
  const lbl = el.btnCheckUpdate.querySelector(".btn-label");
  if (info && info.hasUpdate) {
    el.btnCheckUpdate.classList.add("has-update");
    el.btnCheckUpdate.title = `Update tersedia: ChromeBox v${info.latestVersion}`;
    if (lbl) lbl.textContent = `Update v${info.latestVersion}!`;
  } else {
    el.btnCheckUpdate.classList.remove("has-update");
    el.btnCheckUpdate.title = "Cek pembaruan dari GitHub";
    if (lbl) lbl.textContent = state.updateChecking ? "Mengecek..." : "Cek Update";
  }

  if (!info || !info.hasUpdate || state.updateDismissed) {
    el.updateBar.classList.add("hidden");
    el.updateBar.innerHTML = "";
    return;
  }

  el.updateBar.innerHTML = `
    <div class="update-bar-row">
      <div class="update-bar-text">
        <span class="login-status-badge login-status-success">Update Tersedia</span>
        <strong>ChromeBox v${esc(info.latestVersion)}</strong>
        <span>(terpasang v${esc(info.currentVersion)})</span>
      </div>
      <div class="scan-job-btns">
        <button class="mini-pill-btn green" id="btnOpenUpdateModal">Lihat &amp; Update</button>
        <button class="mini-pill-btn gray" id="btnDismissUpdateBar">Tutup</button>
      </div>
    </div>
  `;
  el.updateBar.classList.remove("hidden");
}

function openUpdateModal(info) {
  const hasUpd = Boolean(info && info.hasUpdate);
  const sizeTxt = info?.installerSize ? ` (${formatBytesMb(info.installerSize)})` : "";
  const canAutoInstall = Boolean(hasUpd && info?.installerUrl && info?.installerName);
  const notesText = (info?.releaseNotes || "").trim() || "Tidak ada catatan rilis tambahan.";

  openModal(`
    <div class="modal-header">
      <h2>${hasUpd ? `Pembaruan Tersedia: v${esc(info.latestVersion)}` : "Pembaruan ChromeBox"}</h2>
      <button class="icon-btn-sm" data-close-modal>${ICONS.close}</button>
    </div>
    <div class="modal-body">
      <div class="mode-preview-pill ${hasUpd ? "mode-auto" : "mode-email"}">
        ${
          hasUpd
            ? `Versi baru <strong>v${esc(info.latestVersion)}</strong> tersedia (terpasang: v${esc(info.currentVersion)})`
            : `ChromeBox sudah versi terbaru (<strong>v${esc(info?.currentVersion || state.appVersion)}</strong>)`
        }
      </div>
      ${
        info?.installerName
          ? `<div class="form-hint">Installer: <code>${esc(info.installerName)}</code>${esc(sizeTxt)}</div>`
          : ""
      }
      <div class="form-field">
        <label>Catatan Rilis (${esc(info?.releaseName || "")})</label>
        <pre class="release-notes-box">${esc(notesText)}</pre>
      </div>
    </div>
    <div class="modal-footer modal-footer-split">
      <button type="button" class="btn-secondary" id="btnModalRecheckUpdate">Cek Ulang</button>
      <div style="display:flex;gap:8px;flex-wrap:wrap;">
        <button type="button" class="btn-secondary" id="btnOpenReleasePage">Buka Halaman Release</button>
        ${
          canAutoInstall
            ? `<button type="button" class="btn-primary" id="btnInstallUpdateNow">Download &amp; Install Otomatis</button>`
            : `<button type="button" class="btn-primary" data-close-modal>Tutup</button>`
        }
      </div>
    </div>
  `);

  document.getElementById("btnModalRecheckUpdate")?.addEventListener("click", async () => {
    await checkForUpdates(true);
  });

  document.getElementById("btnOpenReleasePage")?.addEventListener("click", async () => {
    const url = info?.releaseUrl || "https://github.com/lklock17/ChromeBox/releases";
    try {
      await invoke("open_external_url", { url });
    } catch (err) {
      showToast(String(err), "error");
    }
  });

  const installBtn = document.getElementById("btnInstallUpdateNow");
  if (installBtn) {
    installBtn.addEventListener("click", async () => {
      if (state.updateInstalling) return;
      state.updateInstalling = true;
      installBtn.disabled = true;
      installBtn.textContent = "Mengunduh installer...";
      try {
        await invoke("download_and_install_update", {
          installerUrl: info.installerUrl,
          installerName: info.installerName,
        });
        showToast("Installer dijalankan — ChromeBox akan menutup untuk update...", "success");
      } catch (err) {
        state.updateInstalling = false;
        installBtn.disabled = false;
        installBtn.textContent = "Download & Install Otomatis";
        showToast(String(err), "error");
      }
    });
  }
}

async function checkForUpdates(manual = false) {
  if (state.updateChecking) return;
  state.updateChecking = true;
  renderUpdateBar();
  try {
    const res = await invoke("check_for_updates");
    state.updateInfo = res;
    if (res.hasUpdate) {
      state.updateDismissed = false;
    }
    state.updateChecking = false;
    renderUpdateBar();

    if (manual) {
      if (res.hasUpdate) {
        openUpdateModal(res);
      } else {
        showToast(`ChromeBox sudah versi terbaru (v${res.currentVersion})`, "success");
        openUpdateModal(res);
      }
    }
  } catch (err) {
    state.updateChecking = false;
    renderUpdateBar();
    if (manual) {
      showToast(String(err), "error");
    }
  }
}

async function toggleSplitMode() {
  const next = !state.settings.splitMultiAccounts;
  await persistSettingsPatch({ splitMultiAccounts: next });
  syncSplitModeButton();
  renderSidebarCountsAndGroups();
  renderProfiles();
  showToast(
    next ? "Mode Pisah per Akun aktif" : "Kembali ke tampilan per Profil Chrome",
    "success"
  );
}

function bindEvents() {
  document.querySelectorAll(".sidebar .nav-item[data-filter]").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.activeFilter = btn.getAttribute("data-filter");
      state.selectedProfiles.clear();
      renderSidebarCountsAndGroups();
      renderProfiles();
    });
  });

  el.groupList.addEventListener("click", async (e) => {
    const delBtn = e.target.closest("[data-delete-group]");
    if (delBtn) {
      e.stopPropagation();
      const name = delBtn.getAttribute("data-delete-group");
      try {
        await invoke("delete_group", { name });
        if (state.activeFilter === `group:${name}`) {
          state.activeFilter = "all";
        }
        showToast(`Grup "${name}" dihapus`);
        await loadDashboard(false);
      } catch (err) {
        showToast(String(err), "error");
      }
      return;
    }

    const filterBtn = e.target.closest("[data-group-filter]");
    if (filterBtn) {
      const name = filterBtn.getAttribute("data-group-filter");
      state.activeFilter = `group:${name}`;
      state.selectedProfiles.clear();
      renderSidebarCountsAndGroups();
      renderProfiles();
    }
  });

  el.btnToggleSidebar?.addEventListener("click", toggleSidebar);

  const appWin = getCurrentWindow();
  const syncMaximizeIcon = async () => {
    if (!el.btnWinMax) return;
    try {
      const max = await appWin.isMaximized();
      el.btnWinMax.innerHTML = max ? ICONS.winRestore : ICONS.winMax;
      el.btnWinMax.title = max ? "Restore" : "Maximize";
    } catch {
      // Ignore
    }
  };
  el.btnWinMin?.addEventListener("click", () => appWin.minimize().catch(() => {}));
  el.btnWinMax?.addEventListener("click", async () => {
    try {
      await appWin.toggleMaximize();
      await syncMaximizeIcon();
    } catch {
      // Ignore
    }
  });
  el.btnWinClose?.addEventListener("click", () => appWin.close().catch(() => {}));
  document.getElementById("titlebar")?.addEventListener("dblclick", async (e) => {
    if (e.target.closest("button")) return;
    try {
      await appWin.toggleMaximize();
      await syncMaximizeIcon();
    } catch {
      // Ignore
    }
  });
  window.addEventListener("resize", syncMaximizeIcon);
  syncMaximizeIcon();

  el.btnAddGroup.addEventListener("click", openAddGroupModal);
  el.btnNewProfile.addEventListener("click", () => openNewChromeProfileModal("single"));
  el.btnSettings.addEventListener("click", () => openSettingsModal("general"));
  el.btnCheckUpdate?.addEventListener("click", () => {
    if (state.updateInfo && state.updateInfo.hasUpdate) {
      openUpdateModal(state.updateInfo);
    } else {
      checkForUpdates(true);
    }
  });
  el.updateBar?.addEventListener("click", (e) => {
    if (e.target.closest("#btnOpenUpdateModal") && state.updateInfo) {
      openUpdateModal(state.updateInfo);
    } else if (e.target.closest("#btnDismissUpdateBar")) {
      state.updateDismissed = true;
      renderUpdateBar();
    }
  });
  el.btnSplitMode.addEventListener("click", toggleSplitMode);
  el.btnOpenAuth2fa?.addEventListener("click", () => {
    state.activeFilter = state.activeFilter === "authenticator" ? "all" : "authenticator";
    state.selectedProfiles.clear();
    renderSidebarCountsAndGroups();
    renderProfiles();
  });
  el.btnScanAg.addEventListener("click", openScanModal);
  el.btnRefresh.addEventListener("click", () => {
    state.avatars.clear();
    loadDashboard(true);
  });

  el.searchInput.addEventListener("input", (e) => {
    state.search = e.target.value;
    el.btnClearSearch.classList.toggle("hidden", state.search.length === 0);
    renderProfiles();
  });

  el.btnClearSearch.addEventListener("click", () => {
    state.search = "";
    el.searchInput.value = "";
    el.btnClearSearch.classList.add("hidden");
    el.searchInput.focus();
    renderProfiles();
  });

  el.sortSelect.addEventListener("change", async (e) => {
    await persistSettingsPatch({ sortBy: e.target.value });
    renderProfiles();
  });

  el.btnViewGrid.addEventListener("click", async () => {
    await persistSettingsPatch({ viewMode: "grid" });
    syncViewToggleButtons();
    renderProfiles();
  });

  el.btnViewList.addEventListener("click", async () => {
    await persistSettingsPatch({ viewMode: "list" });
    syncViewToggleButtons();
    renderProfiles();
  });

  el.scanBar.addEventListener("click", async (e) => {
    if (e.target.closest("#btnStopScan")) {
      const snap = await invoke("stop_ag_scan");
      state.scanner = snap;
      renderScanBar();
      showToast("Scan Antigravity dihentikan");
      return;
    }
    if (e.target.closest("#btnScanExtGuide")) {
      openScanModal();
      return;
    }
    const resolveBtn = e.target.closest("[data-resolve-job]");
    if (resolveBtn) {
      const jobId = resolveBtn.getAttribute("data-resolve-job");
      const status = resolveBtn.getAttribute("data-resolve-status");
      const snap = await invoke("resolve_scan_job_manual", { jobId, status });
      state.scanner = snap;
      renderScanBar();
      scheduleDashboardRefresh();
    }
  });

  el.loginBar.addEventListener("click", async (e) => {
    const cancelBtn = e.target.closest("[data-cancel-login]");
    if (cancelBtn) {
      const jobId = cancelBtn.getAttribute("data-cancel-login");
      state.autoLoginJobs = await invoke("cancel_auto_login_job", { jobId });
      renderLoginBar();
      return;
    }
    const dismissBtn = e.target.closest("[data-dismiss-login]");
    if (dismissBtn) {
      const jobId = dismissBtn.getAttribute("data-dismiss-login");
      state.autoLoginJobs = await invoke("dismiss_auto_login_job", { jobId });
      renderLoginBar();
    }
  });

  el.forwarderBar?.addEventListener("click", async (e) => {
    const otpBtn = e.target.closest("[data-copy-otp]");
    if (otpBtn) {
      const code = otpBtn.getAttribute("data-copy-otp") || "";
      if (await copyTextToClipboard(code)) {
        showToast(`OTP verifikasi disalin: ${code}`, "success");
      }
      return;
    }
    const linkBtn = e.target.closest("[data-open-fwd-link]");
    if (linkBtn) {
      const url = linkBtn.getAttribute("data-open-fwd-link") || "";
      try {
        await invoke("open_external_url", { url });
      } catch (err) {
        showToast(String(err), "error");
      }
      return;
    }
    const cancelBtn = e.target.closest("[data-cancel-forwarder]");
    if (cancelBtn) {
      const jobId = cancelBtn.getAttribute("data-cancel-forwarder");
      state.forwarderJobs = await invoke("cancel_forwarder_job", { jobId });
      renderForwarderBar();
      return;
    }
    const dismissBtn = e.target.closest("[data-dismiss-forwarder]");
    if (dismissBtn) {
      const jobId = dismissBtn.getAttribute("data-dismiss-forwarder");
      state.forwarderJobs = await invoke("dismiss_forwarder_job", { jobId });
      renderForwarderBar();
    }
  });

  el.bulkCreateBar?.addEventListener("click", async (e) => {
    if (e.target.closest("#btnBulkPause")) {
      state.bulkCreate = await invoke("pause_bulk_create");
      renderBulkCreateBar();
      return;
    }
    if (e.target.closest("#btnBulkSkip")) {
      state.bulkCreate = await invoke("skip_bulk_create_current");
      renderBulkCreateBar();
      return;
    }
    if (e.target.closest("#btnBulkStop")) {
      state.bulkCreate = await invoke("stop_bulk_create");
      renderBulkCreateBar();
      return;
    }
    if (e.target.closest("#btnBulkRecap")) {
      openBulkRecapModal();
      return;
    }
    if (e.target.closest("#btnBulkDismiss")) {
      state.bulkCreate = await invoke("dismiss_bulk_create");
      renderBulkCreateBar();
    }
  });

  el.contextBanner.addEventListener("click", async (e) => {
    const launchGroupBtn = e.target.closest("[data-launch-group]");
    if (launchGroupBtn) {
      const group = launchGroupBtn.getAttribute("data-launch-group");
      try {
        const count = await invoke("launch_group_profiles", { group });
        showToast(`Membuka ${count} profil di grup "${group}"...`, "success");
      } catch (err) {
        showToast(String(err), "error");
      }
      return;
    }
    if (e.target.closest("#btnAddCustomProfile")) {
      openCustomProfileModal(null);
      return;
    }
    if (e.target.closest("#btnBannerToggleSplit")) {
      await toggleSplitMode();
      return;
    }
    if (e.target.closest("#btnScanVisibleBanner")) {
      const targets = collectTargetsFromItems(getCombinedItems(), false);
      await startScanTargets(targets, state.settings.scanThreads || 3);
    }
  });

  el.emptyState.addEventListener("click", (e) => {
    if (e.target.closest("#btnResetSearch")) {
      state.search = "";
      el.searchInput.value = "";
      el.btnClearSearch.classList.add("hidden");
      renderProfiles();
    } else if (e.target.closest("#btnEmptyAddCustom")) {
      openCustomProfileModal(null);
    }
  });

  el.selectionBar?.addEventListener("change", (e) => {
    const chk = e.target.closest("#chkSelectAllFiltered");
    if (!chk) return;
    const deletable = getCombinedItems().filter(isItemDeletable);
    if (chk.checked) {
      for (const item of deletable) {
        state.selectedProfiles.add(selectionKeyOf(item));
      }
    } else {
      for (const item of deletable) {
        state.selectedProfiles.delete(selectionKeyOf(item));
      }
    }
    renderProfiles();
  });

  el.selectionBar?.addEventListener("click", (e) => {
    if (e.target.closest("#btnClearSelection")) {
      state.selectedProfiles.clear();
      renderProfiles();
      return;
    }
    if (e.target.closest("#btnSelectLogoutOnly")) {
      const deletable = getCombinedItems().filter(isItemDeletable);
      state.selectedProfiles.clear();
      for (const item of deletable) {
        if (isItemLoggedOut(item)) {
          state.selectedProfiles.add(selectionKeyOf(item));
        }
      }
      renderProfiles();
      return;
    }
    if (e.target.closest("#btnDeleteSelected")) {
      const selected = getSelectedVisibleItems(getCombinedItems());
      if (selected.length > 0) {
        openBulkDeleteConfirmModal(selected);
      }
    }
  });

  el.profileContainer.addEventListener("change", (e) => {
    const chk = e.target.closest(".item-select-checkbox");
    if (!chk) return;
    const key = chk.getAttribute("data-select-key");
    if (!key) return;
    if (chk.checked) {
      state.selectedProfiles.add(key);
    } else {
      state.selectedProfiles.delete(key);
    }
    const host = chk.closest(".profile-row, .profile-card");
    if (host) host.classList.toggle("is-selected", chk.checked);
    renderSelectionBar(getCombinedItems());
  });

  el.profileContainer.addEventListener("click", async (e) => {
    if (e.target.closest("[data-select-wrap]") || e.target.matches(".item-select-checkbox")) {
      return;
    }
    const actionBtn = e.target.closest("[data-action]");
    if (actionBtn) {
      e.stopPropagation();
      const action = actionBtn.getAttribute("data-action");
      const kind = actionBtn.getAttribute("data-kind");
      const id = actionBtn.getAttribute("data-id");

      if (action === "copy-email") {
        await handleCopyEmail(actionBtn.getAttribute("data-email") || "", actionBtn);
      } else if (action === "toggle-accounts") {
        if (state.expandedAccounts.has(id)) {
          state.expandedAccounts.delete(id);
        } else {
          state.expandedAccounts.add(id);
        }
        renderProfiles();
      } else if (action === "cycle-ag") {
        const dir = actionBtn.getAttribute("data-dir");
        const email = actionBtn.getAttribute("data-email") || "";
        const current = actionBtn.getAttribute("data-current") || "";
        await cycleAgStatusManual(dir, email, current);
      } else if (action === "scan-single-account") {
        const directory = actionBtn.getAttribute("data-dir");
        const profileName = actionBtn.getAttribute("data-profile-name") || directory;
        const email = actionBtn.getAttribute("data-email") || "";
        const slotRaw = actionBtn.getAttribute("data-slot");
        const authuser = slotRaw !== null && slotRaw !== "" ? Number(slotRaw) : 0;
        const prof = state.profiles.find((x) => x.directory === directory);
        const customProf = prof ? null : state.customProfiles.find((x) => x.id === directory);
        await startScanTargets(
          [
            {
              directory,
              profileName,
              rawProfileName: prof ? prof.name : customProf?.chromeName || customProf?.name || profileName,
              email,
              authuser,
              customUserDataDir: customProf ? customProf.userDataDir || "" : "",
            },
          ],
          state.settings.scanThreads || 3
        );
      } else if (action === "forwarder") {
        const email = actionBtn.getAttribute("data-email") || "";
        const slotRaw = actionBtn.getAttribute("data-slot");
        const slot = slotRaw !== null && slotRaw !== "" ? Number(slotRaw) : 0;
        openForwarderModal(kind || "standard", id, email, slot);
      } else if (action === "scan-item") {
        const item = getCombinedItems().find((it) => it.id === id);
        if (item) {
          const targets = collectTargetsFromItems([item], false);
          await startScanTargets(targets, state.settings.scanThreads || 3);
        }
      } else if (action === "split-physical") {
        const email = actionBtn.getAttribute("data-email") || "";
        try {
          const createdDir = await invoke("split_account_to_new_profile", { email });
          showToast(`Profil baru "${createdDir}" dibuka untuk login ${email}`, "success");
          setTimeout(() => loadDashboard(false), 2500);
        } catch (err) {
          showToast(String(err), "error");
        }
      } else if (action === "toggle-proxy") {
        if (actionBtn.classList.contains("proxy-loading")) return;
        const wasOn = actionBtn.classList.contains("proxy-on");
        const useApi = !wasOn && state.proxyConfig?.source === "flashproxy_api";
        actionBtn.classList.add("proxy-loading");
        actionBtn.disabled = true;
        if (useApi) {
          showToast("Meng-generate proxy dari FlashProxy API...", "info");
        }
        try {
          const enabled = await invoke("toggle_profile_proxy", { kind, id });
          const toastMsg = enabled
            ? kind === "custom"
              ? "Proxy profil AKTIF (Hijau)"
              : "Proxy profil AKTIF (Hijau) — jika jendela profil ini sedang terbuka, tutup & buka lagi dari ChromeBox"
            : "Proxy profil NONAKTIF (Biru) — koneksi kembali ke IP asli";
          showToast(toastMsg, "success");
          await loadDashboard(false);
        } catch (err) {
          const msg = String(err);
          if (msg.includes("PROXY_API_NOT_CONFIGURED")) {
            showToast("Atur API Key & Plan FlashProxy di Pengaturan → Proxy terlebih dahulu", "error");
            openSettingsModal("proxy");
          } else if (msg.includes("PROXY_POOL_EMPTY")) {
            showToast("Daftar proxy di Pengaturan masih kosong — isi daftar proxy atau pilih FlashProxy API", "error");
            openSettingsModal("proxy");
          } else {
            showToast(msg, "error");
          }
        } finally {
          actionBtn.classList.remove("proxy-loading");
          actionBtn.disabled = false;
        }
      } else if (action === "pin") {
        await togglePin(kind, id);
      } else if (action === "incognito") {
        await launchItem(kind, id, true);
      } else if (action === "folder") {
        await openFolder(kind, id);
      } else if (action === "edit") {
        try {
          if (kind === "custom") {
            openCustomProfileModal(id);
          } else {
            const splitEmail = actionBtn.getAttribute("data-email") || "";
            openEditStandardModal(id, splitEmail);
          }
        } catch (err) {
          showToast(`Gagal membuka form edit: ${err}`, "error");
        }
      } else if (action === "delete-standard") {
        openDeleteProfileConfirmModal(id);
      } else if (action === "delete-custom") {
        openDeleteCustomConfirmModal(id);
      }
      return;
    }

    const card = e.target.closest("[data-launch-dir]");
    if (card) {
      const kind = card.getAttribute("data-launch-kind");
      const dir = card.getAttribute("data-launch-dir");
      const slot = card.getAttribute("data-launch-slot") || "";
      const email = card.getAttribute("data-launch-email") || "";
      await launchItem(kind, dir, false, slot, email);
    }
  });

  el.modalBackdrop.addEventListener("click", (e) => {
    if (e.target === el.modalBackdrop || e.target.closest("[data-close-modal]")) {
      closeModal();
    }
  });

  window.addEventListener("keydown", (e) => {
    if (
      (e.ctrlKey && e.key.toLowerCase() === "k") ||
      (e.key === "/" &&
        document.activeElement.tagName !== "INPUT" &&
        document.activeElement.tagName !== "TEXTAREA")
    ) {
      e.preventDefault();
      el.searchInput.focus();
      el.searchInput.select();
    } else if (e.key === "Escape") {
      if (!el.modalBackdrop.classList.contains("hidden")) {
        closeModal();
      } else if (state.search) {
        state.search = "";
        el.searchInput.value = "";
        el.btnClearSearch.classList.add("hidden");
        renderProfiles();
      }
    } else if (e.key === "F5") {
      e.preventDefault();
      state.avatars.clear();
      loadDashboard(true);
    }
  });

  // Live updates from Rust scanner & periodic elapsed ticker while running
  listen("ag-scan-updated", (event) => {
    if (event && event.payload) {
      state.scanner = event.payload;
      renderScanBar();
    }
    scheduleDashboardRefresh();
  });

  listen("auto-login-updated", (event) => {
    const nextJobs = Array.isArray(event?.payload) ? event.payload : [];
    const prevById = new Map((state.autoLoginJobs || []).map((j) => [j.jobId, j]));
    state.autoLoginJobs = nextJobs;
    renderLoginBar();

    for (const job of nextJobs) {
      const prev = prevById.get(job.jobId);
      if (job.status === "success" && prev?.status !== "success") {
        showToast(`Auto-login Gmail berhasil: ${job.email}`, "success");
        scheduleDashboardRefresh();
        setTimeout(() => loadDashboard(false), 3000);
      } else if (job.status === "failed" && prev?.status !== "failed") {
        showToast(`Auto-login gagal (${job.email}): ${job.step}`, "error");
      }
    }
  });

  listen("bulk-create-updated", (event) => {
    const next = event?.payload;
    if (!next) return;
    const prev = state.bulkCreate || {};
    state.bulkCreate = next;
    renderBulkCreateBar();
    if (next.completed !== prev.completed || (prev.running && !next.running)) {
      scheduleDashboardRefresh();
    }
    if (prev.running && !next.running) {
      showToast(
        `Bulk selesai: ${next.successCount || 0} sukses, ${next.qrCount || 0} verif QR, ${next.failedCount || 0} gagal`,
        (next.failedCount || 0) > 0 && (next.successCount || 0) === 0 ? "error" : "success"
      );
    }
  });

  listen("forwarder-updated", (event) => {
    const nextJobs = Array.isArray(event?.payload) ? event.payload : [];
    const prevById = new Map((state.forwarderJobs || []).map((j) => [j.jobId, j]));
    state.forwarderJobs = nextJobs;
    renderForwarderBar();

    for (const job of nextJobs) {
      const prev = prevById.get(job.jobId);
      if (job.status === "success" && prev?.status !== "success") {
        showToast(`Auto-Forward aktif: ${job.sourceEmail || job.directory} → ${job.targetEmail}`, "success");
        scheduleDashboardRefresh();
      } else if (job.status === "failed" && prev?.status !== "failed") {
        showToast(`Forwarder gagal (${job.targetEmail}): ${job.step}`, "error");
      } else if (job.confirmationCode && !prev?.confirmationCode) {
        showToast(`OTP Gmail Forwarding diterima: ${job.confirmationCode}`, "success");
      }
    }
  });

  el.logBubbleBtn?.addEventListener("click", () => {
    state.logDrawerOpen = !state.logDrawerOpen;
    if (state.logDrawerOpen) {
      state.logUnread = 0;
    }
    renderLogWidget();
  });

  el.btnCloseLogs?.addEventListener("click", () => {
    state.logDrawerOpen = false;
    renderLogWidget();
  });

  el.btnClearLogs?.addEventListener("click", async () => {
    state.logs = [];
    state.logUnread = 0;
    try {
      await invoke("clear_app_logs");
    } catch {
      // Ignore
    }
    renderLogWidget();
  });

  el.btnCopyLogs?.addEventListener("click", async () => {
    if (state.logs.length === 0) {
      showToast("Belum ada log untuk disalin", "info");
      return;
    }
    const text = state.logs
      .map(
        (e) =>
          `[${formatLogTime(e.ts)}] [${String(e.category || "sys").toUpperCase()}] [${String(e.level || "info").toUpperCase()}] ${e.message}`
      )
      .join("\n");
    if (await copyTextToClipboard(text)) {
      const node = document.createElement("div");
      node.className = "toast success";
      node.textContent = `${state.logs.length} baris log disalin`;
      el.toastContainer.appendChild(node);
      setTimeout(() => node.remove(), 2000);
    }
  });

  el.logFilterRow?.addEventListener("click", (e) => {
    const btn = e.target.closest("[data-log-cat]");
    if (!btn) return;
    state.logCategory = btn.getAttribute("data-log-cat") || "all";
    el.logFilterRow.querySelectorAll("[data-log-cat]").forEach((b) => {
      b.classList.toggle("active", b.getAttribute("data-log-cat") === state.logCategory);
    });
    renderLogWidget();
  });

  listen("app-log", (event) => {
    if (event?.payload) {
      appendLogEntry(event.payload);
    }
  });

  listen("app-logs-cleared", () => {
    state.logs = [];
    state.logUnread = 0;
    renderLogWidget();
  });

  el.auth2faView?.addEventListener("input", (e) => {
    if (e.target && e.target.id === "totpQuickSecret") {
      updateTotpQuickPreview(e.target.value);
    }
  });

  el.auth2faView?.addEventListener("click", async (e) => {
    if (e.target.closest("#btnAddTotp") || e.target.closest("#btnAddTotpEmpty")) {
      openTotpModal(null, null);
      return;
    }
    if (e.target.closest("#btnTotpResetSearch")) {
      state.search = "";
      el.searchInput.value = "";
      el.btnClearSearch.classList.add("hidden");
      renderProfiles();
      return;
    }
    if (e.target.closest("#btnImportTotpCreds") || e.target.closest("#btnImportTotpEmpty")) {
      try {
        const res = await invoke("import_totp_from_credentials");
        state.totpEntries = res?.entries || state.totpEntries;
        renderSidebarCountsAndGroups();
        await refreshTotpCodes();
        renderAuth2faView();
        if ((res?.added || 0) > 0) {
          showToast(`${res.added} akun 2FA berhasil diimpor dari profil`, "success");
        } else {
          showToast("Tidak ada secret 2FA baru di kredensial profil", "info");
        }
      } catch (err) {
        showToast(String(err), "error");
      }
      return;
    }
    if (e.target.closest("#btnTotpQuickCopy") && state.totpQuickPreview) {
      if (await copyTextToClipboard(state.totpQuickPreview.code)) {
        showToast(`Kode 2FA disalin: ${formatTotpSix(state.totpQuickPreview.code)}`, "success");
      }
      return;
    }
    if (e.target.closest("#btnTotpQuickSave") && state.totpQuickPreview) {
      openTotpModal(null, {
        name: state.totpQuickPreview.suggestedName || "",
        issuer: state.totpQuickPreview.suggestedIssuer || "",
        secret: state.totpQuickPreview.secret || state.totpQuickInput,
      });
      return;
    }
    const copyBtn = e.target.closest("[data-totp-copy]");
    if (copyBtn) {
      const id = copyBtn.getAttribute("data-totp-copy") || "";
      const info = state.totpCodes[id];
      if (!info || !info.valid) {
        showToast("Kode 2FA belum tersedia atau secret tidak valid", "error");
        return;
      }
      if (await copyTextToClipboard(info.code)) {
        const entry = (state.totpEntries || []).find((x) => x.id === id);
        showToast(
          `Kode 2FA disalin${entry ? ` (${entry.name})` : ""}: ${formatTotpSix(info.code)}`,
          "success"
        );
      }
      return;
    }
    const pinBtn = e.target.closest("[data-totp-pin]");
    if (pinBtn) {
      const id = pinBtn.getAttribute("data-totp-pin") || "";
      try {
        const updated = await invoke("toggle_pin_totp_entry", { id });
        state.totpEntries = updated || [];
        renderAuth2faView();
      } catch (err) {
        showToast(String(err), "error");
      }
      return;
    }
    const editBtn = e.target.closest("[data-totp-edit]");
    if (editBtn) {
      const id = editBtn.getAttribute("data-totp-edit") || "";
      openTotpModal(id, null);
      return;
    }
    const delBtn = e.target.closest("[data-totp-delete]");
    if (delBtn) {
      const id = delBtn.getAttribute("data-totp-delete") || "";
      const entry = (state.totpEntries || []).find((x) => x.id === id);
      if (entry) openDeleteTotpConfirmModal(entry);
    }
  });

  el.otpCepatView?.addEventListener("click", async (e) => {
    if (e.target.closest("#btnOtpOpenSettings") || e.target.closest("#btnOtpOpenSettingsEmpty")) {
      openSettingsModal("otpcepat");
      return;
    }
    if (e.target.closest("#btnOtpRefreshBalance")) {
      const apiKey = (state.otpcepatConfig?.apiKey || "").trim();
      if (!apiKey) {
        openSettingsModal("otpcepat");
        return;
      }
      try {
        const prof = await invoke("otpcepat_check_balance", { apiKey });
        state.otpCache.profile = prof;
        renderOtpCepatView();
        showToast(`Saldo OTPCepat: ${prof.saldo}`, "success");
      } catch (err) {
        showToast(String(err), "error");
      }
      return;
    }
    if (e.target.closest("#btnOtpOrderNow") || e.target.closest("#btnOtpOrderNowEmpty")) {
      const cfg = state.otpcepatConfig || {};
      const effCountryId = (cfg.serviceTier || "promo") !== "regular" ? cfg.countryId || "6" : cfg.countryId;
      if (!cfg.apiKey || !effCountryId || !cfg.serviceId) {
        openSettingsModal("otpcepat");
        return;
      }
      const btn = e.target.closest("button");
      if (btn) btn.disabled = true;
      try {
        const ord = await invoke("otpcepat_order_number", {
          apiKey: cfg.apiKey,
          countryId: effCountryId,
          serviceId: cfg.serviceId,
          operatorId: cfg.operatorId || "random",
        });
        state.otpActiveOrders.unshift({
          orderId: ord.orderId,
          number: ord.number,
          price: ord.price,
          serviceName: cfg.serviceName || cfg.serviceId,
          status: ord.status || "Waiting SMS",
          sms: "",
          otpCode: "",
          received: false,
        });
        renderSidebarCountsAndGroups();
        renderOtpCepatView();
        showToast(`Nomor baru dipesan: ${ord.number}`, "success");
      } catch (err) {
        showToast(String(err), "error");
      } finally {
        if (btn) btn.disabled = false;
      }
      return;
    }
    const copyNum = e.target.closest("[data-otp-copy-num]");
    if (copyNum) {
      const num = copyNum.getAttribute("data-otp-copy-num") || "";
      if (await copyTextToClipboard(num)) {
        showToast(`Nomor HP disalin: ${num}`, "success");
      }
      return;
    }
    const copyCode = e.target.closest("[data-otp-copy-code]");
    if (copyCode) {
      const code = copyCode.getAttribute("data-otp-copy-code") || "";
      if (await copyTextToClipboard(code)) {
        showToast(`Kode OTP disalin: ${code}`, "success");
      }
      return;
    }
    const checkBtn = e.target.closest("[data-otp-check]");
    if (checkBtn) {
      await pollOtpCepatOrder(checkBtn.getAttribute("data-otp-check") || "", false);
      return;
    }
    const setBtn = e.target.closest("[data-otp-set]");
    if (setBtn) {
      const orderId = setBtn.getAttribute("data-otp-set") || "";
      const statusCode = Number(setBtn.getAttribute("data-otp-code")) || 0;
      const apiKey = (state.otpcepatConfig?.apiKey || "").trim();
      try {
        await invoke("otpcepat_update_order_status", { apiKey, orderId, statusCode });
        const idx = state.otpActiveOrders.findIndex((o) => o.orderId === orderId);
        if (idx !== -1) {
          if (statusCode === 2) state.otpActiveOrders[idx].status = "Cancel";
          else if (statusCode === 4) state.otpActiveOrders[idx].status = "Done";
          else if (statusCode === 3) {
            state.otpActiveOrders[idx].status = "Waiting SMS";
            state.otpActiveOrders[idx].received = false;
            state.otpActiveOrders[idx].otpCode = "";
          }
        }
        renderSidebarCountsAndGroups();
        renderOtpCepatView();
        showToast(
          statusCode === 2 ? "Order dibatalkan (refund)" : statusCode === 4 ? "Order ditandai selesai" : "Meminta SMS ulang...",
          "success"
        );
      } catch (err) {
        showToast(String(err), "error");
      }
      return;
    }
    const rmBtn = e.target.closest("[data-otp-remove]");
    if (rmBtn) {
      const orderId = rmBtn.getAttribute("data-otp-remove") || "";
      state.otpActiveOrders = state.otpActiveOrders.filter((o) => o.orderId !== orderId);
      renderSidebarCountsAndGroups();
      renderOtpCepatView();
    }
  });

  let otpPollTick = 0;
  setInterval(() => {
    otpPollTick += 1;
    if (otpPollTick % 4 === 0 && (state.otpActiveOrders || []).length > 0) {
      for (const o of state.otpActiveOrders) {
        const stLc = String(o.status || "").toLowerCase();
        if (!o.received && !stLc.includes("cancel") && stLc !== "done") {
          pollOtpCepatOrder(o.orderId, true);
        }
      }
    }
    if (state.scanner && state.scanner.running) {
      renderScanBar();
    }
    if ((state.autoLoginJobs || []).some((j) => j.status === "launching" || j.status === "running" || j.status === "waiting_manual")) {
      renderLoginBar();
    }
    if ((state.forwarderJobs || []).some((j) => j.status === "launching" || j.status === "running" || j.status === "waiting_otp" || j.status === "waiting_manual")) {
      renderForwarderBar();
    }
    if (state.activeFilter === "authenticator" || state.totpModalActive?.preview) {
      if (currentTotpPeriod() !== state.totpLastPeriod) {
        if (state.activeFilter === "authenticator") {
          refreshTotpCodes();
          if (state.totpQuickInput.trim()) {
            updateTotpQuickPreview(state.totpQuickInput);
          }
        }
        if (state.totpModalActive?.preview?.secret) {
          invoke("preview_totp_input", { raw: state.totpModalActive.preview.secret })
            .then((res) => {
              if (state.totpModalActive) {
                state.totpModalActive.preview = res;
                patchAuth2faLiveDisplay();
              }
            })
            .catch(() => {});
        }
      } else {
        patchAuth2faLiveDisplay();
      }
    }
  }, 1000);

  window.addEventListener("focus", () => refreshOpenProfiles());
  setInterval(() => {
    if (!document.hidden) {
      refreshOpenProfiles();
    }
  }, 2500);
}

hydrateStaticIcons();
bindEvents();
invoke("get_app_logs")
  .then((list) => {
    if (Array.isArray(list) && list.length > 0) {
      state.logs = list.slice(-300);
      renderLogWidget();
    }
  })
  .catch(() => {});
loadDashboard(false).then(() => {
  if (state.settings.autoCheckUpdates !== false) {
    setTimeout(() => checkForUpdates(false), 2500);
  }
});
