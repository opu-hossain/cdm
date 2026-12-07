// Shared Chromium/Firefox background implementation. Only the API alias and
// documented browser API differences are conditional; all policy and wire
// handling stays in this file so the two extensions cannot silently diverge.
const cdmApi = typeof browser !== "undefined" ? browser : chrome;
const CDM_BROWSER = typeof browser !== "undefined" ? "firefox" : "chromium";
const HOST_NAME = "org.cdm.browser";
const YOUTUBE_SESSION_MS = 120000;
const HEADER_WINDOW_MS = 10000;
const MEDIA_TTL_MS = 600000;
const MEDIA_MAX = 64;
const EMPTY_SELECTION = Object.freeze({video: "", audio: "", subtitle: ""});

let hostPort = null;
let hostCapabilities = null; // Null means a legacy host has not replied to hello.
const pendingOffers = new Map();
const interceptedItems = new Map();
const restoreBypass = new Map();
const enabledOrigins = new Set(); // Session consent remains process-memory only.
const observedHeaders = new Map();
const youtubeSessions = new Map();
const youtubeWaiters = new Map();
const youtubeRefreshes = new Map();
const mediaCandidates = new Map();
const mediaInflight = new Map();
const queueDownloads = new Map();
const popupListWaiters = new Map();
let mediaCaptureEnabled = false;
let mediaScriptSync = Promise.resolve();
let badgeError = "";

cdmLog.load(cdmApi);

function originFor(url) {
  try {
    const parsed = new URL(url);
    return ["http:", "https:"].includes(parsed.protocol) &&
      !parsed.username && !parsed.password ? parsed.origin : null;
  } catch (_) { return null; }
}

function safeValue(value, limit) {
  return typeof value === "string" && !/[\r\n\0]/.test(value) &&
    new TextEncoder().encode(value).length <= limit ? value : "";
}

function requestId() {
  return crypto.randomUUID();
}

function normalizeOrigins(input) {
  if (!Array.isArray(input) || input.length > 64) throw new Error("Invalid origin policy");
  return [...new Set(input.map(value => {
    const origin = originFor(value);
    if (!origin || origin !== value) throw new Error("Invalid origin policy");
    return origin;
  }))];
}

function normalizeSiteModes(input = {}) {
  if (!input || typeof input !== "object" || Array.isArray(input) ||
      Object.keys(input).length > 64) throw new Error("Invalid site mode policy");
  const result = Object.create(null);
  for (const [origin, mode] of Object.entries(input)) {
    if (originFor(origin) !== origin || !["ask", "always", "never"].includes(mode))
      throw new Error("Invalid site mode policy");
    result[origin] = mode;
  }
  return result;
}

const policy = {
  filters: CdmFilters.normalize(), sites: [], modes: Object.create(null),
  authorizationOrigins: new Set(), mediaDetection: false, valid: true
};

function applyStoredPolicy(stored) {
  try {
    const filters = CdmFilters.normalize(stored.interceptionFilters);
    const sites = CdmFilters.normalizeSites(stored.siteExclusions);
    const modes = normalizeSiteModes(stored.siteModes);
    const authorizationOrigins = new Set(normalizeOrigins(stored.authorizationOrigins || []));
    policy.filters = filters;
    policy.sites = sites;
    policy.modes = modes;
    policy.authorizationOrigins = authorizationOrigins;
    policy.mediaDetection = stored.mediaDetection === true;
    policy.valid = true;
    purgeRevokedAuthorization();
  } catch (_) {
    // Invalid or unavailable settings fail closed for automatic interception.
    policy.valid = false;
  }
}

function refreshPolicy() {
  return cdmApi.storage.sync.get(["interceptionFilters", "siteExclusions",
    "siteModes", "authorizationOrigins", "mediaDetection"])
    .then(applyStoredPolicy).catch(() => { policy.valid = false; });
}
refreshPolicy();

function siteMode(url) {
  return policy.modes[originFor(url) || ""] || "ask";
}

function showSkip(reason) {
  cdmApi.action.setBadgeBackgroundColor({color: "#687785"});
  cdmApi.action.setBadgeText({text: "SKIP"});
  cdmApi.action.setTitle({title: `cdm: left in browser (${reason})`});
}

function automaticDecision(item) {
  const url = item.finalUrl || item.url || "";
  if (!/^https?:\/\//i.test(url) || (item.state && item.state !== "in_progress"))
    return {allowed: false, reason: "unsupported download"};
  if (!policy.valid) return {allowed: false, reason: "filters could not be loaded"};
  const mode = siteMode(url);
  if (mode === "never" || CdmFilters.excluded(url, policy.sites))
    return {allowed: false, reason: "site is excluded"};
  // "Always" bypasses filters for this origin. "Ask" preserves the existing
  // native-offer flow and applies filters; "Never" leaves the file in browser.
  const reason = mode === "always" ? "" : CdmFilters.reason(item, policy.filters);
  return reason ? {allowed: false, reason} : {allowed: true, mode};
}

function youtubeVideoIdFromPage(value) {
  try {
    const page = new URL(value);
    if (page.protocol !== "https:" || !["www.youtube.com", "m.youtube.com",
        "www.youtube-nocookie.com"].includes(page.hostname)) return "";
    const id = page.pathname === "/watch" ? page.searchParams.get("v") || "" :
      page.pathname.startsWith("/embed/") ? page.pathname.slice(7).split("/")[0] : "";
    return /^[A-Za-z0-9_-]{1,32}$/.test(id) ? id : "";
  } catch (_) { return ""; }
}

function clearYouTubeEntry(entry) {
  if (entry?.session) CdmYouTubeSabrCapture.clear(entry.session);
  if (entry) entry.session = null;
}

function clearYouTubeTab(tabId) {
  clearYouTubeEntry(youtubeSessions.get(tabId));
  youtubeSessions.delete(tabId);
  const waiter = youtubeWaiters.get(tabId);
  if (waiter) waiter.finish(false);
}

function clearAllYouTube() {
  for (const entry of youtubeSessions.values()) clearYouTubeEntry(entry);
  youtubeSessions.clear();
  for (const waiter of [...youtubeWaiters.values()]) waiter.finish(false);
  youtubeWaiters.clear();
}

function observeYouTubePlayback(details) {
  if (!mediaCaptureEnabled || details.incognito || details.tabId < 0) return;
  try {
    const initiator = new URL(details.initiator || details.originUrl ||
      details.documentUrl || "");
    if (!["www.youtube.com", "m.youtube.com", "www.youtube-nocookie.com"]
        .includes(initiator.hostname) || initiator.protocol !== "https:") return;
    const session = CdmYouTubeSabrCapture.parseRequest(details);
    if (!session) return;
    const previous = youtubeSessions.get(details.tabId);
    clearYouTubeEntry(previous);
    if (youtubeSessions.size >= 64 && !previous)
      clearYouTubeTab(youtubeSessions.keys().next().value);
    const entry = {session, at: Date.now(), videoId: youtubeVideoIdFromPage(
      details.documentUrl || details.originUrl || "")};
    youtubeSessions.set(details.tabId, entry);
    settleYouTubeWaiter(details.tabId, entry);
  } catch (_) { /* Other requests and malformed playback data are ignored. */ }
}

function youtubeSession(tabId, videoId) {
  const entry = youtubeSessions.get(tabId);
  if (!entry) return null;
  if (Date.now() - entry.at > YOUTUBE_SESSION_MS) {
    clearYouTubeTab(tabId);
    return null;
  }
  // Unbound or different-video authorization is never reused after SPA navigation.
  return entry.videoId === videoId ? entry.session : null;
}

function forgetOldHeaders() {
  const now = Date.now();
  for (const [url, samples] of observedHeaders) {
    const recent = samples.filter(sample => now - sample.at <= HEADER_WINDOW_MS);
    if (recent.length) observedHeaders.set(url, recent);
    else observedHeaders.delete(url);
  }
}

function purgeRevokedAuthorization() {
  for (const [url, samples] of observedHeaders) {
    const origin = originFor(url);
    if (!policy.authorizationOrigins.has(origin)) {
      for (const sample of samples) delete sample.fields.authorization;
    }
  }
  for (const candidate of mediaCandidates.values()) {
    if (!policy.authorizationOrigins.has(originFor(candidate.url)))
      delete candidate.context?.authorization;
  }
}

function observeSendHeaders(details) {
  if (details.incognito) return;
  const origin = originFor(details.url || "");
  if (!origin || !enabledOrigins.has(origin)) return;
  forgetOldHeaders();
  const fields = {};
  for (const header of details.requestHeaders || []) {
    const name = String(header.name || "").toLowerCase();
    if (name === "user-agent") fields.user_agent = safeValue(header.value, 256);
    if (name === "referer") fields.referer = safeValue(header.value, 2048);
    if (name === "origin") fields.origin = safeValue(header.value, 512);
    if (name === "accept") fields.accept = safeValue(header.value, 1024);
    if (name === "authorization" && policy.authorizationOrigins.has(origin))
      fields.authorization = safeValue(header.value, 4096);
  }
  const samples = observedHeaders.get(details.url) || [];
  samples.push({at: Date.now(), fields,
    cookieStoreId: safeValue(details.cookieStoreId || details.storeId || "", 128),
    topLevelSite: originFor(details.topLevelSite || details.documentUrl ||
      details.initiator || details.originUrl || "") || ""});
  observedHeaders.set(details.url, samples.slice(-2));
  if (observedHeaders.size > 128)
    observedHeaders.delete(observedHeaders.keys().next().value);
}

function cookiePart(entry) {
  if (!/^[A-Za-z0-9_.$-]+$/.test(entry.name || "") ||
      typeof entry.value !== "string" || /[;\r\n\0]/.test(entry.value)) return "";
  return `${entry.name}=${entry.value}`;
}

function mergeCookies(reads) {
  const seen = new Set(), parts = [];
  let bytes = 0;
  for (const read of reads) {
    if (read.status !== "fulfilled" || !Array.isArray(read.value)) continue;
    for (const entry of read.value) {
      const part = cookiePart(entry);
      if (!part) continue;
      // Base cookies are read first. A partitioned cookie with the same
      // name/domain/path cannot be represented distinctly in a Cookie header.
      const identity = `${entry.name}\n${entry.domain || ""}\n${entry.path || "/"}`;
      if (seen.has(identity)) continue;
      seen.add(identity);
      bytes += new TextEncoder().encode(part).length + (parts.length ? 2 : 0);
      if (bytes > 4096) return "";
      parts.push(part);
    }
  }
  return parts.join("; ");
}

async function offerContext(item, url) {
  if (item.incognito) return {}; // Private browsing is always excluded.
  const origin = originFor(url);
  if (!origin || !enabledOrigins.has(origin)) return {};
  const allowed = await cdmApi.permissions.contains({
    permissions: ["cookies", "webRequest"], origins: [`${origin}/*`]
  }).catch(() => false);
  if (!allowed || !enabledOrigins.has(origin)) return {};
  forgetOldHeaders();
  const samples = observedHeaders.get(url) || [];
  observedHeaders.delete(url);
  const sample = samples.length === 1 ? samples[0] : null;
  const fields = sample?.fields || {};
  const result = {};
  for (const [field, limit] of [["user_agent", 256], ["referer", 2048],
      ["origin", 512], ["accept", 1024]]) {
    const fallback = field === "referer" ? item.referrer : "";
    const value = safeValue(fields[field] || fallback || "", limit);
    if (value) result[field] = value;
  }
  if (policy.authorizationOrigins.has(origin)) {
    const authorization = safeValue(fields.authorization, 4096);
    if (authorization) result.authorization = authorization;
  }
  try {
    const query = {url};
    const storeId = safeValue(item.cookieStoreId || item.storeId ||
      sample?.cookieStoreId || "", 128);
    const partitioned = CDM_BROWSER === "chromium" ?
      originFor(item.topLevelSite || sample?.topLevelSite || item.referrer || "") : null;
    // Firefox correlates its cookie store; Chromium reads both unpartitioned
    // and partitioned cookies when a top-level site is available.
    if (CDM_BROWSER === "firefox" && storeId) query.storeId = storeId;
    const reads = [cdmApi.cookies.getAll(query)];
    if (CDM_BROWSER === "chromium" && partitioned)
      reads.push(cdmApi.cookies.getAll({url,
        partitionKey: {topLevelSite: partitioned}}));
    const results = await Promise.allSettled(reads);
    const partitionFailed = CDM_BROWSER === "chromium" && partitioned &&
      results.at(-1)?.status !== "fulfilled";
    const cookie = partitionFailed ? "" : mergeCookies(results);
    if (!enabledOrigins.has(origin)) return {};
    if (cookie) result.cookie = cookie;
  } catch (_) {
    // Revocation or browser cookie restrictions leave the offer URL-only.
  }
  return result;
}

function publicError(fallback) {
  // Browser/native errors can contain URLs or header values. UI and logs get a
  // bounded generic status instead of displaying potentially secret text.
  return safeValue(fallback, 160) || "cdm browser integration error";
}

function activeDownload(row) {
  return ["queued", "starting", "in_progress", "downloading", "active", "finishing",
    "paused", "resuming"].includes(row.state);
}

function updateQueueBadge() {
  if (badgeError) {
    cdmApi.action.setBadgeBackgroundColor({color: "#a34448"});
    cdmApi.action.setBadgeText({text: "!"});
    cdmApi.action.setTitle({title: `cdm: ${badgeError}`});
    return;
  }
  const active = [...queueDownloads.values()].filter(activeDownload);
  let badge = active.length ? String(active.length) : "";
  if (active.length === 1 && active[0].totalBytes > 0) {
    const percent = Math.max(0, Math.min(100,
      Math.floor(active[0].receivedBytes * 100 / active[0].totalBytes)));
    badge = `${percent}%`;
  }
  if (!active.length && enabledOrigins.size) badge = "ON";
  cdmApi.action.setBadgeBackgroundColor({color: active.length ? "#2276a5" : "#687785"});
  cdmApi.action.setBadgeText({text: badge});
  cdmApi.action.setTitle({title: active.length
    ? `cdm: ${active.length} active download${active.length === 1 ? "" : "s"}`
    : "Core Download Manager"});
}

function showError(message = "Native host error") {
  badgeError = publicError(message);
  updateQueueBadge();
  cdmLog.error(badgeError);
}

function clearError() {
  badgeError = "";
  updateQueueBadge();
}

function replayKey(url, filename) {
  return `${url}\n${filename}`;
}

function restoreOffer(record) {
  if (!record || !record.canceled || record.restored || record.userTerminal || record.completed)
    return;
  record.restored = true; // Set before calling the API: exactly one restore attempt.
  if (record.requestId) pendingOffers.delete(record.requestId);
  if (record.itemId !== null) interceptedItems.delete(record.itemId);
  const key = replayKey(record.url, record.filename);
  restoreBypass.set(key, Date.now());
  if (restoreBypass.size > 64) restoreBypass.delete(restoreBypass.keys().next().value);
  try {
    const options = {url: record.url};
    if (record.filename) options.filename = record.filename;
    const result = cdmApi.downloads.download(options);
    if (result?.catch) result.catch(() => showError("Could not restore the browser download"));
  } catch (_) { showError("Could not restore the browser download"); }
}

function finishOffer(record, state) {
  if (!record) return;
  if (state === "complete") record.completed = true;
  if (["canceled", "dismissed"].includes(state)) record.userTerminal = true;
  if (state === "error" || state === "failed" || state === "skipped") {
    restoreOffer(record);
    return;
  }
  if (record.requestId) pendingOffers.delete(record.requestId);
  if (record.itemId !== null) interceptedItems.delete(record.itemId);
}

function boundedId(value) {
  if (Number.isSafeInteger(value) && value >= 0) return value;
  return typeof value === "string" && value.length > 0 && value.length <= 128 &&
    !/[\r\n\0]/.test(value) ? value : null;
}

function safeCount(value) {
  return Number.isSafeInteger(value) && value >= 0 ? value : 0;
}

function sanitizeDownload(message) {
  const id = boundedId(message.id ?? message.download_id ?? message.offer_id);
  if (id === null) return null;
  const totalBytes = safeCount(message.total_bytes ?? message.totalBytes);
  const receivedBytes = Math.min(totalBytes || Number.MAX_SAFE_INTEGER,
    safeCount(message.bytes_received ?? message.received_bytes ??
      message.downloaded_bytes ?? message.receivedBytes));
  const speedBps = safeCount(message.speed_bps ?? message.speedBps);
  const etaSeconds = safeCount(message.eta_seconds ?? message.etaSeconds);
  const state = safeValue(message.state || message.status || "unknown", 32).toLowerCase() || "unknown";
  return {id, filename: CdmMediaManifest.cleanFilename(message.filename || message.name || ""),
    state, totalBytes, receivedBytes, speedBps, etaSeconds};
}

function broadcastPopup(message) {
  try {
    const sent = cdmApi.runtime.sendMessage?.(message);
    if (sent?.catch) sent.catch(() => {});
  } catch (_) { /* No popup is listening. */ }
}

function updateQueue(message) {
  const row = sanitizeDownload(message);
  if (!row) return;
  queueDownloads.delete(String(row.id));
  queueDownloads.set(String(row.id), row);
  while (queueDownloads.size > 256) queueDownloads.delete(queueDownloads.keys().next().value);
  updateQueueBadge();
  broadcastPopup({type: "cdm_popup_state", download: row});
}

function settlePopupLists(message) {
  const rows = (Array.isArray(message.downloads) ? message.downloads :
    Array.isArray(message.items) ? message.items : []).map(sanitizeDownload)
    .filter(Boolean).slice(0, 256);
  queueDownloads.clear();
  for (const row of rows) queueDownloads.set(String(row.id), row);
  updateQueueBadge();
  const waiters = message.request_id && popupListWaiters.has(message.request_id)
    ? [[message.request_id, popupListWaiters.get(message.request_id)]] : [...popupListWaiters];
  for (const [id, waiter] of waiters) {
    clearTimeout(waiter.timer);
    popupListWaiters.delete(id);
    waiter.reply({ok: true, downloads: rows});
  }
  broadcastPopup({type: "cdm_popup_list_state", downloads: rows});
}

function handleNativeMessage(message) {
  if (!message || typeof message.type !== "string") return;
  if (message.type === "hello" || message.type === "hello_reply") {
    hostCapabilities = Array.isArray(message.capabilities)
      ? new Set(message.capabilities.filter(value => typeof value === "string").slice(0, 64))
      : new Set();
    return;
  }
  if (message.type === "download_list") { settlePopupLists(message); return; }
  if (message.type === "download_state") {
    updateQueue(message);
    const state = String(message.state || message.status || "").toLowerCase();
    const record = pendingOffers.get(message.request_id);
    if (record && ["error", "failed"].includes(state)) restoreOffer(record);
    if (record && ["complete", "done"].includes(state)) finishOffer(record, "complete");
    return;
  }
  const record = pendingOffers.get(message.request_id);
  if (message.type === "error") {
    showError("Native host could not process the download");
    if (record) restoreOffer(record);
  } else if (message.type === "offer_skipped") {
    if (record) restoreOffer(record);
    showSkip("site is excluded");
  } else if (message.type === "offer_registered") {
    if (record) {
      record.accepted = true;
      if (record.canceled && !record.erased && cdmApi.downloads.erase) {
        record.erased = true;
        try {
          const erased = cdmApi.downloads.erase({id: record.itemId});
          if (erased?.catch) erased.catch(() => showError("Could not erase the browser history entry"));
        } catch (_) { showError("Could not erase the browser history entry"); }
      }
    }
    clearError();
  } else if (message.type === "offer_state") {
    updateQueue(message);
    if (["error", "failed"].includes(message.state)) {
      restoreOffer(record);
      showError("The cdm download failed");
    } else if (["complete", "dismissed", "canceled"].includes(message.state))
      finishOffer(record, message.state);
  } else if (message.type === "download_command_result" && message.ok === false) {
    showError("The download command was rejected");
  }
}

function connectHost() {
  if (hostPort) return hostPort;
  const port = cdmApi.runtime.connectNative(HOST_NAME);
  hostPort = port;
  hostCapabilities = null;
  port.onMessage.addListener(handleNativeMessage);
  port.onDisconnect.addListener(() => {
    if (hostPort === port) hostPort = null;
    for (const record of [...pendingOffers.values()]) restoreOffer(record);
    for (const [id, waiter] of popupListWaiters) {
      clearTimeout(waiter.timer);
      waiter.reply({ok: false, error: "Native host disconnected"});
      popupListWaiters.delete(id);
    }
    if (queueDownloads.size) updateQueueBadge();
  });
  const version = safeValue(cdmApi.runtime.getManifest?.().version || "0.4.0.1", 32);
  port.postMessage({type: "hello", protocol: 1, browser: CDM_BROWSER,
    extension_version: version,
    capabilities: ["list_downloads", "download_command", "download_state",
      "offer_state", "media_selection"]});
  return port;
}

async function offerDownload(item, url, options = {}) {
  const {automatic = false, media = null, selection = null, record = null} = options;
  const id = requestId();
  const entry = record || {itemId: null, url, filename: CdmMediaManifest.cleanFilename(
    (item.filename || "").split(/[\\/]/).pop() || ""), canceled: false,
    restored: false, accepted: false, userTerminal: false, completed: false};
  entry.requestId = id;
  pendingOffers.set(id, entry);
  try {
    if (automatic && (siteMode(url) === "never" || CdmFilters.excluded(url, policy.sites))) {
      restoreOffer(entry);
      showSkip("site is excluded");
      return false;
    }
    let context = media ? {...media.context} : await offerContext(item, url);
    if (media) {
      const origin = originFor(url);
      const allowed = origin && enabledOrigins.has(origin) &&
        await cdmApi.permissions.contains({permissions: ["cookies", "webRequest"],
          origins: [`${origin}/*`]}).catch(() => false);
      if (!allowed) context = {};
      if (!policy.authorizationOrigins.has(origin)) delete context.authorization;
    }
    if (media?.youtubeSession) {
      const userAgent = typeof navigator === "undefined" ? "" : safeValue(navigator.userAgent, 256);
      context = {...context, referer: media.pageReferrer || "",
        ...(userAgent ? {user_agent: userAgent} : {})};
    }
    const port = connectHost();
    port.postMessage({type: "set_site_exclusions", sites: policy.sites});
    port.postMessage({
      type: media ? "media_offer" : "download_offer",
      ...(media ? {kind: media.kind} : {}),
      ...(media?.youtubeItag ? {youtube_itag: media.youtubeItag} : {}),
      ...(media?.youtubeSession ? {youtube_sabr_url: media.youtubeSession.url,
        youtube_request: media.youtubeSession.request,
        youtube_height: media.youtubeHeight} : {}),
      ...(media && ["hls", "dash"].includes(media.kind)
        ? {selection: selection || {...EMPTY_SELECTION}} : {}),
      automatic, request_id: id, url,
      referrer: media?.pageReferrer || context.referer || "",
      filename: entry.filename, mime: safeValue(item.mime || "", 128),
      total_bytes: item.totalBytes > 0 ? item.totalBytes : 0,
      browser: CDM_BROWSER, ...context
    });
    return true;
  } catch (_) {
    restoreOffer(entry);
    if (!entry.canceled) {
      pendingOffers.delete(id);
      if (entry.itemId !== null) interceptedItems.delete(entry.itemId);
    }
    showError("Could not contact the cdm native host");
    return false;
  }
}

function beginAutomatic(item) {
  const id = item.id;
  if (!Number.isSafeInteger(id) || id < 0 || interceptedItems.has(id)) return null;
  const decision = automaticDecision(item);
  if (!decision.allowed) {
    if (decision.reason !== "unsupported download") showSkip(decision.reason);
    return null;
  }
  const url = item.finalUrl || item.url || "";
  const filename = CdmMediaManifest.cleanFilename((item.filename || "").split(/[\\/]/).pop() || "");
  if (restoreBypass.get(replayKey(url, filename))) {
    restoreBypass.delete(replayKey(url, filename));
    return null;
  }
  const record = {itemId: id, url, filename, item: {...item}, canceled: false,
    restored: false, accepted: false, userTerminal: false, completed: false};
  interceptedItems.set(id, record);
  while (interceptedItems.size > 128)
    interceptedItems.delete(interceptedItems.keys().next().value);
  // This call happens before any Promise, cookie read, or header capture.
  let cancellation;
  try { cancellation = cdmApi.downloads.cancel(id); }
  catch (_) {
    interceptedItems.delete(id);
    showError("Could not cancel the browser download");
    return null;
  }
  record.ready = Promise.resolve(cancellation).then(async () => {
    record.canceled = true;
    await offerDownload(record.item, url, {automatic: true, record});
    record.item = null; // Only replay-safe URL/filename remain pending.
  }).catch(() => {
    interceptedItems.delete(id);
    showError("Could not cancel the browser download");
  });
  return record;
}

// Chromium can cancel before a filename is committed. The listener is
// deliberately synchronous: suggest() is called exactly once now, so returning
// true (the async-suggest convention) would be incorrect.
if (CDM_BROWSER === "chromium" && cdmApi.downloads.onDeterminingFilename) {
  cdmApi.downloads.onDeterminingFilename.addListener((item, suggest) => {
    const record = beginAutomatic(item);
    if (record && typeof suggest === "function") {
      try { suggest({filename: record.filename || "cdm-download", conflictAction: "uniquify"}); }
      catch (_) { /* Cancellation still owns the interception. */ }
    }
    return false;
  });
}

// Firefox uses onCreated as its early fallback. Chromium also keeps this for
// browser versions/situations where onDeterminingFilename was not dispatched.
cdmApi.downloads.onCreated.addListener(async item => {
  if (interceptedItems.has(item.id)) return;
  await refreshPolicy();
  if (interceptedItems.has(item.id)) return;
  const record = beginAutomatic(item);
  if (record?.ready) await record.ready;
});

async function setSessionOrigin(origin, enabled) {
  if (!origin) return false;
  const pattern = `${origin}/*`;
  if (!enabled) {
    enabledOrigins.delete(origin);
    for (const candidate of mediaCandidates.values())
      if (originFor(candidate.url) === origin) candidate.context = {};
    for (const url of observedHeaders.keys())
      if (originFor(url) === origin) observedHeaders.delete(url);
    await cdmApi.permissions.remove({origins: [pattern]}).catch(() => false);
    updateQueueBadge();
    return true;
  }
  // Called directly by a toolbar/popup user gesture.
  const granted = await cdmApi.permissions.request({permissions: ["cookies", "webRequest"],
    origins: [pattern]}).catch(() => false);
  if (!granted) return false;
  enabledOrigins.add(origin);
  clearError();
  return true;
}

cdmApi.action.setTitle({title: "Core Download Manager"});
cdmApi.action.onClicked?.addListener(async tab => {
  // Kept for browsers/embedders that disable default_popup at runtime.
  const origin = originFor(tab.url || "");
  if (origin) await setSessionOrigin(origin, !enabledOrigins.has(origin));
});

cdmApi.runtime.onInstalled.addListener(async () => {
  try {
    if (CDM_BROWSER === "chromium") {
      await new Promise(resolve => cdmApi.contextMenus.removeAll(() => resolve()));
    } else await cdmApi.contextMenus.removeAll();
    cdmApi.contextMenus.create({id: "cdm-download-link", title: "Download link with cdm",
      contexts: ["link"], targetUrlPatterns: ["http://*/*", "https://*/*"]});
    cdmApi.contextMenus.create({id: "cdm-download-page", title: "Download page with cdm",
      contexts: ["page"], documentUrlPatterns: ["http://*/*", "https://*/*"]});
  } catch (_) { showError("Could not create the context menu"); }
});

cdmApi.contextMenus.onClicked.addListener(async (info, tab) => {
  const url = info.menuItemId === "cdm-download-link" ? info.linkUrl :
    info.menuItemId === "cdm-download-page" ? info.pageUrl || tab?.url : "";
  if (!originFor(url)) return;
  await offerDownload({referrer: info.pageUrl || "", incognito: !!tab?.incognito}, url);
});

function pruneMedia() {
  for (const [key, value] of mediaCandidates) {
    if (Date.now() - value.at > MEDIA_TTL_MS) {
      if (value.youtube) CdmYouTubeSabrCapture.clear(value.youtubeSession);
      mediaCandidates.delete(key);
    }
  }
  const now = Date.now();
  for (const [key, at] of restoreBypass)
    if (now - at > 30000) restoreBypass.delete(key);
}

async function probeYouTube(sender) {
  if (!CdmYouTubeProbe.isYouTubePage(sender.url) || !sender.tab?.id ||
      !await cdmApi.permissions.contains({permissions: ["webRequest"],
        origins: ["http://*/*", "https://*/*"]}).catch(() => false)) return null;
  const injected = await cdmApi.scripting.executeScript({
    target: {tabId: sender.tab.id, frameIds: [sender.frameId]},
    world: "MAIN", func: CdmYouTubeProbe.pageProbe
  });
  const result = injected?.[0]?.result;
  // pageProbe checks MAIN-world location against its player response. This is
  // essential because MessageSender.url can be stale after SPA navigation.
  const expectedId = result?.videoId;
  if (typeof expectedId !== "string" || !/^[A-Za-z0-9_-]{1,32}$/.test(expectedId) ||
      !Array.isArray(result.formats)) return null;
  const title = safeValue(result.title, 180) || "Video";
  const formats = [];
  for (const format of result.formats.slice(0, 16)) {
    if (!Number.isInteger(format.itag) || format.itag < 0 ||
        !safeValue(format.quality, 32) || format.mime !== "video/mp4" ||
        !Number.isSafeInteger(format.totalBytes) || format.totalBytes < 0) continue;
    if (format.adaptive === true) {
      formats.push({...format, url: `https://www.youtube.com/watch?v=${expectedId}`});
      continue;
    }
    if (!safeValue(format.url, 2047)) continue;
    let endpoint;
    try { endpoint = new URL(format.url); } catch (_) { continue; }
    const host = endpoint.hostname;
    if (endpoint.protocol !== "https:" || endpoint.username || endpoint.password ||
        (endpoint.port && endpoint.port !== "443") || host === "localhost" ||
        host.endsWith(".localhost") || host.endsWith(".local") || host.endsWith(".internal") ||
        /^[0-9.]+$/.test(host) || host.includes(":")) continue;
    formats.push(format);
  }
  return {videoId: expectedId, title, formats};
}

function youtubeFilename(title, quality) {
  const stem = title.replace(/[\\/\x00-\x1f\x7f]/g, "_").trim().slice(0, 120) || "Video";
  return `${stem} ${quality}.mp4`;
}

async function validateCurrentYouTube(sender, expectedId) {
  let currentSender = sender;
  if (cdmApi.tabs?.get) {
    const tab = await cdmApi.tabs.get(sender.tab.id).catch(() => null);
    if (!tab || tab.incognito || youtubeVideoIdFromPage(tab.url || "") !== expectedId) return null;
    currentSender = {...sender, url: tab.url, tab: {...sender.tab, ...tab}};
  }
  const found = await probeYouTube(currentSender).catch(() => null);
  return found?.videoId === expectedId ? {found, sender: currentSender} : null;
}

async function settleYouTubeWaiter(tabId, entry) {
  const waiter = youtubeWaiters.get(tabId);
  if (!waiter || waiter.done) return;
  const valid = await validateCurrentYouTube(waiter.sender, waiter.videoId);
  if (youtubeSessions.get(tabId) !== entry || waiter.done) return;
  if (valid) {
    entry.videoId = waiter.videoId; // Binding does not extend the original expiry.
    waiter.finish(true);
  }
}

function refreshYouTubeSession(sender, videoId) {
  if (youtubeSession(sender.tab.id, videoId)) return Promise.resolve(true);
  if (youtubeRefreshes.has(sender.tab.id)) return youtubeRefreshes.get(sender.tab.id);
  const task = (async () => {
    const valid = await validateCurrentYouTube(sender, videoId);
    if (!valid) return false;
    const currentSender = valid.sender;
    if (youtubeSession(sender.tab.id, videoId)) return true;
    const unbound = youtubeSessions.get(sender.tab.id);
    if (unbound && !unbound.videoId && Date.now() - unbound.at <= YOUTUBE_SESSION_MS) {
      // The request was genuinely observed within the original TTL; only its
      // page/video relationship was missing. Validate the player before binding.
      unbound.videoId = videoId;
      return true;
    }
    let resolveWaiter;
    const waiter = {videoId, sender: currentSender, done: false, timer: null,
      promise: new Promise(resolve => { resolveWaiter = resolve; })};
    waiter.finish = result => {
      if (waiter.done) return;
      waiter.done = true;
      clearTimeout(waiter.timer);
      if (youtubeWaiters.get(sender.tab.id) === waiter) youtubeWaiters.delete(sender.tab.id);
      resolveWaiter(result === true);
    };
    youtubeWaiters.set(sender.tab.id, waiter);
    waiter.timer = setTimeout(() => waiter.finish(false), 6500);
    // A concurrent playback request can satisfy the waiter without a nudge.
    const existing = youtubeSessions.get(sender.tab.id);
    if (existing) settleYouTubeWaiter(sender.tab.id, existing);
    try {
      const nudged = await cdmApi.scripting.executeScript({
        target: {tabId: sender.tab.id, frameIds: [sender.frameId]},
        world: "MAIN", func: CdmYouTubeProbe.playbackNudge, args: [videoId]
      });
      const result = nudged?.[0]?.result;
      if (result && result.videoId !== videoId) waiter.finish(false);
      // If a mocked/older page has no nudge function, a freshly bound request
      // observed during the probe is still usable; otherwise wait for events.
    } catch (_) { waiter.finish(false); }
    return waiter.promise;
  })().finally(() => youtubeRefreshes.delete(sender.tab.id));
  youtubeRefreshes.set(sender.tab.id, task);
  return task;
}

function publicMedia(candidate, includeTab = false) {
  const row = {id: candidate.id, kind: candidate.kind, mime: candidate.mime,
    filename: candidate.filename, totalBytes: candidate.totalBytes || 0,
    quality: candidate.quality || "", refreshRequired: candidate.refreshRequired === true,
    supported: candidate.supported !== false,
    reason: safeValue(candidate.reason || "", 160)};
  if (["hls", "dash"].includes(candidate.kind))
    row.tracks = candidate.tracks || {video: [], audio: [], subtitle: []};
  if (includeTab) { row.tabId = candidate.tabId; row.frameId = candidate.frameId; }
  return row;
}

function mediaIdentity(url) {
  try {
    const parsed = new URL(url);
    for (const key of [...parsed.searchParams.keys()]) {
      if (/^(?:sig|signature|token|expires?|expire|auth|auth_key|policy|key-pair-id|hdnts|hdnea|x-amz-.+)$/i.test(key))
        parsed.searchParams.delete(key);
    }
    parsed.hash = "";
    return parsed.href;
  } catch (_) { return ""; }
}

function pageIdentity(details) {
  const value = details.documentUrl || details.originUrl || details.initiator || "";
  const youtubeId = youtubeVideoIdFromPage(value);
  if (youtubeId) return `youtube:${youtubeId}`;
  try {
    const page = new URL(value);
    return `${page.origin}${page.pathname}`;
  } catch (_) { return "page"; }
}

async function readManifest(url, kind) {
  if (typeof fetch !== "function")
    return {supported: false, reason: "Manifest inspection is unavailable",
      tracks: {video: [], audio: [], subtitle: []}};
  let controller, timer, bytes;
  try {
    controller = typeof AbortController === "function" ? new AbortController() : null;
    timer = setTimeout(() => controller?.abort(), 8000);
    const credentials = enabledOrigins.has(originFor(url)) ? "include" : "omit";
    const response = await fetch(url, {method: "GET", credentials, cache: "no-store",
      ...(controller ? {signal: controller.signal} : {})});
    if (!response.ok || !response.body?.getReader)
      return {supported: false, reason: "Bounded manifest reading is unsupported",
        tracks: {video: [], audio: [], subtitle: []}};
    const reader = response.body.getReader();
    const chunks = [];
    let length = 0;
    while (true) {
      const {done, value} = await reader.read();
      if (done) break;
      if (!(value instanceof Uint8Array)) throw new Error("invalid chunk");
      length += value.byteLength;
      if (length > CdmMediaManifest.MAX_BYTES) {
        await reader.cancel().catch(() => {});
        return {supported: false, reason: "Manifest exceeds 1 MiB",
          tracks: {video: [], audio: [], subtitle: []}};
      }
      chunks.push(value);
    }
    bytes = new Uint8Array(length);
    let offset = 0;
    for (const chunk of chunks) { bytes.set(chunk, offset); offset += chunk.length; chunk.fill(0); }
    return CdmMediaManifest.inspect(kind, bytes);
  } catch (_) {
    return {supported: false, reason: "Manifest could not be inspected",
      tracks: {video: [], audio: [], subtitle: []}};
  } finally {
    clearTimeout(timer);
    if (bytes) bytes.fill(0);
  }
}

async function captureMedia(details) {
  if (details.incognito || details.tabId < 0 || details.method !== "GET" ||
      details.statusCode < 200 || details.statusCode >= 300 || !originFor(details.url) ||
      new TextEncoder().encode(details.url).length > 2047 || !mediaCaptureEnabled ||
      policy.mediaDetection !== true || CdmFilters.excluded(details.url, policy.sites)) return;
  const mime = safeValue((details.responseHeaders || []).find(header =>
    String(header.name || "").toLowerCase() === "content-type")?.value || "", 127);
  const kind = CdmFilters.mediaKind(details.url, mime);
  if (!kind) return;
  const frameId = Number.isInteger(details.frameId) && details.frameId >= 0 ? details.frameId : 0;
  const hasManifest = [...mediaCandidates.values()].some(value =>
    value.tabId === details.tabId && value.frameId === frameId &&
    ["hls", "dash"].includes(value.kind));
  if (CdmFilters.playbackFragment(details.url, kind, details.statusCode,
      details.responseHeaders, hasManifest)) return;
  const key = `${details.tabId}\n${frameId}\n${pageIdentity(details)}\n${kind}\n${mediaIdentity(details.url)}`;
  const existing = mediaCandidates.get(key);
  if (mediaInflight.has(key) || (existing && existing.url === details.url)) return;
  mediaInflight.set(key, true);
  try {
    const allowed = await cdmApi.permissions.contains({permissions: ["webRequest"],
      origins: ["http://*/*", "https://*/*"]}).catch(() => false);
    if (!allowed || !mediaCaptureEnabled || policy.mediaDetection !== true) return;
    pruneMedia();
    const context = await offerContext({incognito: false, referrer: details.documentUrl || ""}, details.url);
    if (!mediaCaptureEnabled || policy.mediaDetection !== true) return;
    const inspection = ["hls", "dash"].includes(kind) ? await readManifest(details.url, kind) : null;
    const totalBytes = CdmMediaManifest.responseSize(kind, details.statusCode, details.responseHeaders);
    const candidate = {id: existing?.id || requestId(), url: details.url, kind, mime,
      totalBytes, filename: CdmMediaManifest.responseFilename(details.url, details.responseHeaders),
      tabId: details.tabId, frameId, context, at: Date.now(),
      // Inspection is an optional picker enhancement. Its failure never blocks
      // the daemon's established Automatic-quality HLS/DASH engine path.
      supported: true, reason: inspection?.reason || "", tracks: inspection?.tracks || undefined,
      refreshRequired: false};
    if (mediaCandidates.size >= MEDIA_MAX && !existing) {
      const video = [...mediaCandidates].find(([, entry]) => entry.kind === "video" && !entry.youtube);
      if (!video && kind === "video") return;
      mediaCandidates.delete(video ? video[0] : mediaCandidates.keys().next().value);
    }
    mediaCandidates.set(key, candidate);
  } finally { mediaInflight.delete(key); }
}

function observeMediaHeaders(details) {
  // The returned task is useful to browser tests; webRequest ignores it.
  return captureMedia(details).catch(() => {});
}

let headerObserverRegistered = false;
let mediaObserverRegistered = false;
let youtubeObserverRegistered = false;
const MEDIA_SCRIPT_ID = "cdm-media-overlay";

async function ensureMediaOverlay(tabId, tab) {
  if (!mediaCaptureEnabled || !Number.isInteger(tabId) || tab?.incognito || !originFor(tab?.url || "")) return;
  try {
    const allowed = await cdmApi.permissions.contains({permissions: ["webRequest"],
      origins: ["http://*/*", "https://*/*"]}).catch(() => false);
    if (!allowed || !mediaCaptureEnabled) return;
    await cdmApi.scripting.executeScript({target: {tabId, allFrames: true}, files: ["media_overlay.js"]});
  } catch (_) { /* Restricted/closed pages cannot be injected. */ }
}

function queueMediaScriptSync() {
  mediaScriptSync = mediaScriptSync.then(async () => {
    const stored = await cdmApi.storage.sync.get("mediaDetection");
    const enabled = stored.mediaDetection === true &&
      await cdmApi.permissions.contains({permissions: ["webRequest"],
        origins: ["http://*/*", "https://*/*"]}).catch(() => false);
    mediaCaptureEnabled = enabled;
    policy.mediaDetection = stored.mediaDetection === true;
    if (!enabled) { mediaCandidates.clear(); clearAllYouTube(); }
    const registered = await cdmApi.scripting.getRegisteredContentScripts({ids: [MEDIA_SCRIPT_ID]});
    if (enabled && registered[0]?.allFrames !== true) {
      if (registered.length) await cdmApi.scripting.unregisterContentScripts({ids: [MEDIA_SCRIPT_ID]});
      await cdmApi.scripting.registerContentScripts([{id: MEDIA_SCRIPT_ID, js: ["media_overlay.js"],
        matches: ["http://*/*", "https://*/*"], allFrames: true, runAt: "document_idle"}]);
    } else if (!enabled && registered.length) {
      await cdmApi.scripting.unregisterContentScripts({ids: [MEDIA_SCRIPT_ID]});
    }
    if (enabled && cdmApi.tabs?.query) {
      const tabs = await cdmApi.tabs.query({url: ["http://*/*", "https://*/*"]});
      await Promise.allSettled(tabs.map(tab => ensureMediaOverlay(tab.id, tab)));
    }
  }).catch(() => { cdmLog.error("Could not synchronize media detection permissions"); });
}

function registerOptionalObservers() {
  const webRequest = cdmApi.webRequest;
  if (!webRequest) return;
  if (!headerObserverRegistered && webRequest.onSendHeaders) {
    const options = ["requestHeaders", "extraHeaders"];
    try {
      webRequest.onSendHeaders.addListener(observeSendHeaders,
        {urls: ["http://*/*", "https://*/*"]}, options);
      headerObserverRegistered = true;
    } catch (_) {
      // Some Firefox 109 builds reject extraHeaders. Retry explicitly instead
      // of silently losing all request observation; sensitive fields still use
      // the same allowlist and per-origin consent checks.
      if (CDM_BROWSER !== "firefox") return;
      try {
        webRequest.onSendHeaders.addListener(observeSendHeaders,
          {urls: ["http://*/*", "https://*/*"]}, ["requestHeaders"]);
        headerObserverRegistered = true;
        cdmLog.warn("extraHeaders unavailable; using Firefox requestHeaders fallback");
      } catch (_) { /* Retry when the optional permission is granted. */ }
    }
  }
  if (!mediaObserverRegistered && webRequest.onHeadersReceived) {
    try {
      webRequest.onHeadersReceived.addListener(observeMediaHeaders,
        {urls: ["http://*/*", "https://*/*"]}, ["responseHeaders"]);
      mediaObserverRegistered = true;
    } catch (_) { /* Retry after a permission grant. */ }
  }
  if (!youtubeObserverRegistered && webRequest.onBeforeRequest) {
    try {
      webRequest.onBeforeRequest.addListener(observeYouTubePlayback,
        {urls: ["https://*.googlevideo.com/videoplayback*"]}, ["requestBody"]);
      youtubeObserverRegistered = true;
    } catch (_) { /* Retry after a permission grant. */ }
  }
}
registerOptionalObservers();
queueMediaScriptSync();
cdmApi.permissions?.onAdded?.addListener(() => { registerOptionalObservers(); queueMediaScriptSync(); });
cdmApi.permissions?.onRemoved?.addListener(() => {
  mediaCandidates.clear();
  clearAllYouTube();
  mediaCaptureEnabled = false;
  queueMediaScriptSync();
});

async function listYouTube(sender, refresh = false) {
  if (!policy.mediaDetection || !mediaCaptureEnabled) return [];
  const found = await probeYouTube(sender).catch(() => null);
  if (!found || !policy.mediaDetection || !mediaCaptureEnabled) return [];
  for (const [key, value] of mediaCandidates) {
    if (value.youtube && value.tabId === sender.tab.id && value.frameId === sender.frameId &&
        value.youtube.videoId !== found.videoId) mediaCandidates.delete(key);
  }
  let rows = [];
  for (const format of found.formats) {
    const session = format.adaptive === true ? youtubeSession(sender.tab.id, found.videoId) : null;
    const refreshRequired = format.adaptive === true && !CdmYouTubeSabrCapture.select(session,
      format.itag, format);
    const filename = youtubeFilename(found.title, format.quality);
    const key = `youtube\n${sender.tab.id}\n${sender.frameId}\n${found.videoId}\n${format.itag}`;
    if (!mediaCandidates.has(key) && mediaCandidates.size >= MEDIA_MAX)
      mediaCandidates.delete(mediaCandidates.keys().next().value);
    const id = mediaCandidates.get(key)?.id || requestId();
    mediaCandidates.set(key, {id, url: format.url, kind: "video", mime: format.mime, filename,
      totalBytes: format.totalBytes, quality: format.quality, tabId: sender.tab.id,
      frameId: sender.frameId, context: {}, pageReferrer: sender.url,
      youtube: {videoId: found.videoId, itag: format.itag, adaptive: format.adaptive === true},
      youtubeItag: format.adaptive === true ? format.itag : 0, refreshRequired,
      supported: true, reason: refreshRequired ? "Fresh playback authorization is required" : "",
      at: Date.now()});
    rows.push({id, kind: "video", filename, quality: format.quality, totalBytes: format.totalBytes,
      refreshRequired, supported: true, reason: refreshRequired ? "Refresh required" : ""});
  }
  if (refresh && rows.some(row => row.refreshRequired)) {
    const refreshed = await refreshYouTubeSession(sender, found.videoId);
    if (refreshed) return listYouTube(sender, false);
    rows = rows.map(row => ({...row, refreshRequired: row.refreshRequired,
      reason: row.refreshRequired ? "Keep the video playing and refresh again" : row.reason}));
  }
  return rows;
}

async function offerCandidate(candidate, sender, selectionInput) {
  if (!candidate || candidate.supported === false) return {ok: false, unsupported: true};
  let selection = null;
  if (["hls", "dash"].includes(candidate.kind)) {
    selection = CdmMediaManifest.validSelection(candidate, selectionInput);
    if (!selection) return {ok: false};
  }
  const allowed = await cdmApi.permissions.contains({permissions: ["webRequest"],
    origins: ["http://*/*", "https://*/*"]}).catch(() => false);
  if (!allowed || !policy.mediaDetection || !mediaCaptureEnabled)
    return {ok: false, reason: "media permission"};
  let media = candidate;
  if (candidate.youtube) {
    let valid = await validateCurrentYouTube(sender, candidate.youtube.videoId);
    if (!valid) return {ok: false, reason: "current video"};
    let format = valid.found.formats.find(item => item.itag === candidate.youtube.itag &&
      (item.adaptive === true) === candidate.youtube.adaptive);
    if (!format) return {ok: false, reason: "format"};
    if (format.adaptive === true && !CdmYouTubeSabrCapture.select(
        youtubeSession(sender.tab.id, candidate.youtube.videoId), format.itag, format)) {
      const refreshed = await refreshYouTubeSession(valid.sender, candidate.youtube.videoId);
      if (!refreshed) return {ok: false, refreshRequired: true};
      valid = await validateCurrentYouTube(valid.sender, candidate.youtube.videoId);
      format = valid?.found.formats.find(item => item.itag === candidate.youtube.itag &&
        item.adaptive === true);
      if (!format) return {ok: false, refreshRequired: true};
    }
    candidate.url = format.url;
    candidate.totalBytes = format.totalBytes;
    candidate.youtubeItag = format.adaptive === true ? format.itag : 0;
    let sabrSelection = null, youtubeHeight = 0;
    if (format.adaptive === true) {
      sabrSelection = CdmYouTubeSabrCapture.select(
        youtubeSession(sender.tab.id, candidate.youtube.videoId), format.itag, format);
      youtubeHeight = parseInt(format.quality, 10);
      if (!sabrSelection || !Number.isInteger(youtubeHeight) || youtubeHeight < 1 || youtubeHeight > 4320)
        return {ok: false, refreshRequired: true};
    }
    media = {...candidate, youtubeSession: sabrSelection, youtubeHeight};
  }
  const ok = await offerDownload(candidate, candidate.url, {media, selection});
  return {ok, ...(ok ? {} : {reason: "native offer"}),
    ...(candidate.refreshRequired ? {refreshRequired: !ok} : {})};
}

async function activeTab() {
  const tabs = await cdmApi.tabs?.query?.({active: true, currentWindow: true}) || [];
  return tabs[0] || null;
}

function popupRows(tabId) {
  pruneMedia();
  return [...mediaCandidates.values()].filter(value => !value.youtube && value.tabId === tabId)
    .map(value => publicMedia(value, true)).slice(0, MEDIA_MAX);
}

async function popupMedia(refresh = false) {
  const tab = await activeTab();
  if (!tab?.id || tab.incognito || !policy.mediaDetection || !mediaCaptureEnabled) return [];
  const rows = popupRows(tab.id);
  if (CdmYouTubeProbe.isYouTubePage(tab.url || "")) {
    const youtube = await listYouTube({tab, frameId: 0, url: tab.url}, refresh);
    rows.push(...youtube.map(row => ({...row, tabId: tab.id, frameId: 0})));
  }
  return rows.slice(0, MEDIA_MAX);
}

async function popupList(reply) {
  if (hostCapabilities && !hostCapabilities.has("list_downloads")) {
    reply({ok: false, supported: false, downloads: []});
    return;
  }
  try {
    const port = connectHost(), id = requestId();
    const timer = setTimeout(() => {
      const waiter = popupListWaiters.get(id);
      if (waiter) { popupListWaiters.delete(id); waiter.reply({ok: false, downloads: []}); }
    }, 5000);
    popupListWaiters.set(id, {reply, timer});
    while (popupListWaiters.size > 8) {
      const oldest = popupListWaiters.keys().next().value;
      clearTimeout(popupListWaiters.get(oldest).timer);
      popupListWaiters.get(oldest).reply({ok: false, downloads: []});
      popupListWaiters.delete(oldest);
    }
    port.postMessage({type: "list_downloads", request_id: id});
  } catch (_) { reply({ok: false, downloads: []}); }
}

async function popupSite() {
  const tab = await activeTab(), origin = originFor(tab?.url || "");
  return {origin: origin || "", mode: origin ? siteMode(origin) : "ask",
    session: !!origin && enabledOrigins.has(origin),
    authorization: !!origin && policy.authorizationOrigins.has(origin)};
}

function storageSet(value) {
  return cdmApi.storage.sync.set(value);
}

cdmApi.runtime.onMessage.addListener((message, sender, reply) => {
  const extensionUrl = cdmApi.runtime.getURL("");
  const fromExtension = typeof sender.url === "string" && sender.url.startsWith(extensionUrl);
  const fromOptions = sender.url === cdmApi.runtime.getURL("options.html") &&
    ["cdm_media_list", "cdm_media_offer"].includes(message?.type);
  const fromPopup = sender.url === cdmApi.runtime.getURL("popup.html") &&
    String(message?.type || "").startsWith("cdm_popup_");
  const pageTypes = ["cdm_media_list_tab", "cdm_media_offer_tab", "cdm_youtube_formats_tab"];
  const fromPage = Number.isInteger(sender.tab?.id) && !sender.tab.incognito &&
    Number.isInteger(sender.frameId) && sender.frameId >= 0 && !!originFor(sender.url) &&
    pageTypes.includes(message?.type);
  if (!fromOptions && !fromPopup && !fromPage) return;
  (async () => {
    pruneMedia();
    if (fromPopup) {
      if (message.type === "cdm_popup_list") { await popupList(reply); return; }
      if (message.type === "cdm_popup_site") { reply(await popupSite()); return; }
      if (message.type === "cdm_popup_media") { reply(await popupMedia(message.refresh === true)); return; }
      if (message.type === "cdm_popup_set_site_mode") {
        const tab = await activeTab(), origin = originFor(tab?.url || "");
        if (!origin || !["ask", "always", "never"].includes(message.mode)) { reply({ok: false}); return; }
        const modes = {...policy.modes, [origin]: message.mode};
        await storageSet({siteModes: modes});
        policy.modes = normalizeSiteModes(modes);
        reply({ok: true});
        return;
      }
      if (message.type === "cdm_popup_set_session") {
        const tab = await activeTab(), origin = originFor(tab?.url || "");
        reply({ok: await setSessionOrigin(origin, message.enabled === true)});
        return;
      }
      if (message.type === "cdm_popup_set_authorization") {
        const tab = await activeTab(), origin = originFor(tab?.url || "");
        if (!origin) { reply({ok: false}); return; }
        const origins = new Set(policy.authorizationOrigins);
        if (message.enabled === true) {
          const granted = await cdmApi.permissions.request({permissions: ["cookies", "webRequest"],
            origins: [`${origin}/*`]}).catch(() => false);
          if (!granted) { reply({ok: false}); return; }
          origins.add(origin);
        } else origins.delete(origin);
        const values = [...origins];
        await storageSet({authorizationOrigins: values});
        policy.authorizationOrigins = new Set(values);
        purgeRevokedAuthorization();
        reply({ok: true});
        return;
      }
      if (message.type === "cdm_popup_command") {
        const id = boundedId(message.id);
        if (id === null || !["pause", "resume", "cancel", "open_file", "open_folder"].includes(message.action) ||
            (hostCapabilities && !hostCapabilities.has("download_command"))) {
          reply({ok: false}); return;
        }
        try {
          connectHost().postMessage({type: "download_command", id, action: message.action,
            request_id: requestId()});
          reply({ok: true});
        } catch (_) { reply({ok: false}); }
        return;
      }
      if (message.type === "cdm_popup_media_offer") {
        const tab = await activeTab();
        const candidate = [...mediaCandidates.values()].find(value => value.id === message.id &&
          value.tabId === tab?.id && value.frameId === message.frameId);
        if (!candidate || !tab || tab.incognito) { reply({ok: false}); return; }
        reply(await offerCandidate(candidate, {tab, frameId: candidate.frameId, url: tab.url},
          message.selection));
        return;
      }
      reply({ok: false});
      return;
    }
    if (!policy.mediaDetection || !mediaCaptureEnabled) {
      mediaCandidates.clear();
      clearAllYouTube();
    }
    if (message.type === "cdm_youtube_formats_tab") {
      reply(await listYouTube(sender, message.refresh === true));
      return;
    }
    if (message.type === "cdm_media_list" || message.type === "cdm_media_list_tab") {
      reply([...mediaCandidates.values()].filter(value => !value.youtube &&
        (fromOptions || (value.tabId === sender.tab.id && value.frameId === sender.frameId)))
        .map(value => publicMedia(value, fromOptions)));
      return;
    }
    const selected = [...mediaCandidates].find(([, value]) => value.id === message.id &&
      (!value.youtube || !fromOptions) && (fromOptions ||
        (value.tabId === sender.tab.id && value.frameId === sender.frameId)));
    if (!selected) { reply({ok: false}); return; }
    const [key, candidate] = selected;
    const result = await offerCandidate(candidate, sender, message.selection);
    if (result.ok) mediaCandidates.delete(key);
    reply(result);
  })().catch(() => {
    reply(["cdm_media_list", "cdm_media_list_tab", "cdm_youtube_formats_tab", "cdm_popup_media"]
      .includes(message.type) ? [] : {ok: false});
  });
  return true;
});

cdmApi.storage.onChanged.addListener((changes, area) => {
  if (area !== "sync") return;
  try {
    if (changes.interceptionFilters)
      policy.filters = CdmFilters.normalize(changes.interceptionFilters.newValue);
    if (changes.siteExclusions)
      policy.sites = CdmFilters.normalizeSites(changes.siteExclusions.newValue);
    if (changes.siteModes) policy.modes = normalizeSiteModes(changes.siteModes.newValue);
    if (changes.authorizationOrigins) {
      policy.authorizationOrigins = new Set(normalizeOrigins(changes.authorizationOrigins.newValue || []));
      purgeRevokedAuthorization();
    }
    policy.valid = true;
  } catch (_) { policy.valid = false; }
  if (changes.mediaDetection) {
    policy.mediaDetection = changes.mediaDetection.newValue === true;
    if (!policy.mediaDetection) {
      mediaCandidates.clear();
      clearAllYouTube();
      mediaCaptureEnabled = false;
    }
    queueMediaScriptSync();
  }
});

cdmApi.tabs?.onRemoved?.addListener(tabId => {
  clearYouTubeTab(tabId);
  for (const [key, value] of mediaCandidates) if (value.tabId === tabId) mediaCandidates.delete(key);
});

cdmApi.tabs?.onUpdated?.addListener((tabId, change, tab) => {
  if (change.url) {
    // Includes normal and same-document SPA URL updates in supported browsers.
    clearYouTubeTab(tabId);
    for (const [key, value] of mediaCandidates) if (value.tabId === tabId) mediaCandidates.delete(key);
  }
  if (change.status === "complete") ensureMediaOverlay(tabId, tab);
});
