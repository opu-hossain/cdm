const api = typeof browser !== "undefined" ? browser : chrome;
const downloadsNode = document.getElementById("downloads");
const mediaNode = document.getElementById("media");
let downloads = [], media = [];
const send = message => api.runtime.sendMessage(message);
const text = value => document.createTextNode(String(value ?? ""));
const bytes = value => !Number.isSafeInteger(value) || value <= 0 ? "unknown" :
  value >= 1048576 ? `${(value / 1048576).toFixed(1)} MB` : `${(value / 1024).toFixed(1)} KB`;
const speed = value => Number.isSafeInteger(value) && value > 0 ? `${bytes(value)}/s` : "—";
const eta = value => !Number.isSafeInteger(value) || value <= 0 ? "ETA unknown" :
  value >= 3600 ? `${Math.floor(value / 3600)}h ${Math.floor(value % 3600 / 60)}m` :
  `${Math.floor(value / 60)}m ${value % 60}s`;
function element(tag, className, value) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (value !== undefined) node.textContent = String(value);
  return node;
}
function button(label, action, primary = false) {
  const node = element("button", primary ? "primary" : "", label);
  node.type = "button";
  node.addEventListener("click", action);
  return node;
}
function status(message, error = false) {
  const node = document.getElementById("status");
  node.textContent = message;
  node.classList.toggle("error", error);
}
function active(row) {
  return ["active", "queued", "in_progress", "downloading", "finishing", "paused"].includes(row.state);
}
function renderDownloads() {
  downloadsNode.replaceChildren();
  document.getElementById("downloads-empty").hidden = downloads.length > 0;
  for (const row of downloads.slice(0, 30)) {
    const card = element("div", "row");
    card.appendChild(element("div", "row-title", row.filename || `Download ${row.id}`));
    const total = row.totalBytes > 0 ? ` of ${bytes(row.totalBytes)}` : "";
    card.appendChild(element("div", "row-meta", `${row.state} · ${bytes(row.receivedBytes)}${total} · ${speed(row.speedBps)} · ${eta(row.etaSeconds)}`));
    if (row.totalBytes > 0 && active(row)) {
      const progress = document.createElement("progress");
      progress.max = row.totalBytes;
      progress.value = Math.min(row.receivedBytes, row.totalBytes);
      card.appendChild(progress);
    }
    const actions = element("div", "actions");
    if (active(row)) {
      const toggle = row.state === "paused" ? "resume" : "pause";
      actions.appendChild(button(toggle === "pause" ? "Pause" : "Resume", async () => {
        await send({type: "cdm_popup_command", id: row.id, action: toggle});
        refreshDownloads();
      }));
      actions.appendChild(button("Cancel", async () => {
        await send({type: "cdm_popup_command", id: row.id, action: "cancel"});
        refreshDownloads();
      }));
    }
    if (row.state === "done") {
      actions.appendChild(button("Open file", () => send({type: "cdm_popup_command", id: row.id, action: "open_file"}), true));
      actions.appendChild(button("Open folder", () => send({type: "cdm_popup_command", id: row.id, action: "open_folder"})));
    }
    if (actions.children.length) card.appendChild(actions);
    downloadsNode.appendChild(card);
  }
}
function trackSelect(kind, tracks, automatic) {
  const select = document.createElement("select");
  select.dataset.kind = kind;
  select.setAttribute("aria-label", kind);
  select.appendChild(new Option(automatic, ""));
  for (const track of tracks || []) {
    const label = track.quality || track.name || track.language || track.label ||
      (track.bandwidth ? `${Math.round(track.bandwidth / 1000)} kbps` : track.id);
    const detail = track.language && track.language !== label ? ` · ${track.language}` : "";
    select.appendChild(new Option(`${label}${detail}`, track.id));
  }
  if (!tracks?.length) select.disabled = true;
  return select;
}
function renderMedia() {
  mediaNode.replaceChildren();
  document.getElementById("media-empty").hidden = media.length > 0;
  for (const row of media) {
    const card = element("div", "row");
    card.appendChild(element("div", "row-title", row.filename || "Detected media"));
    card.appendChild(element("div", "row-meta", `${row.kind} · ${row.quality || "Automatic quality"} · ${bytes(row.totalBytes)}${row.refreshRequired ? " · Refresh required" : ""}`));
    const selectors = element("div", "track-selects");
    const videos = row.tracks?.video || [];
    const audio = row.kind === "dash" ? row.tracks?.audio || [] : [];
    const video = trackSelect("video", videos, "Automatic quality");
    const sound = trackSelect("audio", audio, "Automatic audio");
    if (videos.length || row.kind === "hls" || row.kind === "dash") selectors.appendChild(video);
    if (audio.length) selectors.appendChild(sound);
    if (selectors.children.length) card.appendChild(selectors);
    const actions = element("div", "actions");
    const download = button(row.refreshRequired ? "Refresh and download" : "Download with cdm", async () => {
      download.disabled = true;
      try {
        const result = await send({type: "cdm_popup_media_offer", id: row.id,
          frameId: row.frameId || 0, selection: {video: video.value, audio: sound.value, subtitle: ""}});
        if (!result?.ok) {
          status(result?.refreshRequired ? "Keep the video playing and try again." : "This media could not be offered.", true);
        } else {
          status("Review the offer in cdm.");
          card.remove();
        }
      } finally { download.disabled = false; }
    }, true);
    actions.appendChild(download);
    card.appendChild(actions);
    mediaNode.appendChild(card);
  }
}
async function refreshDownloads() {
  const result = await send({type: "cdm_popup_list"});
  if (Array.isArray(result?.downloads)) {
    downloads = result.downloads;
    document.getElementById("connection").textContent = result.ok === false ? "Limited connection" : "Connected";
    renderDownloads();
  }
}
async function refreshMedia(refresh = false) {
  media = await send({type: "cdm_popup_media", refresh}) || [];
  renderMedia();
}
async function refreshSite() {
  const site = await send({type: "cdm_popup_site"});
  document.getElementById("origin").textContent = site?.origin || "No HTTP site selected";
  document.getElementById("site-mode").value = site?.mode || "ask";
  document.getElementById("session").checked = site?.session === true;
  document.getElementById("authorization").checked = site?.authorization === true;
  for (const id of ["site-mode", "session", "authorization"])
    document.getElementById(id).disabled = !site?.origin;
}
document.getElementById("refresh-downloads").addEventListener("click", refreshDownloads);
document.getElementById("refresh-media").addEventListener("click", () => refreshMedia(true));
document.getElementById("options").addEventListener("click", () => api.runtime.openOptionsPage());
document.getElementById("site-mode").addEventListener("change", async event => {
  const result = await send({type: "cdm_popup_set_site_mode", mode: event.target.value});
  if (!result?.ok) status("Could not save the site mode.", true);
});
document.getElementById("session").addEventListener("change", async event => {
  const result = await send({type: "cdm_popup_set_session", enabled: event.target.checked});
  if (!result?.ok) { event.target.checked = !event.target.checked; status("Site permission was not granted.", true); }
});
document.getElementById("authorization").addEventListener("change", async event => {
  const result = await send({type: "cdm_popup_set_authorization", enabled: event.target.checked});
  if (!result?.ok) { event.target.checked = !event.target.checked; status("Authorization permission was not granted.", true); }
});
api.runtime.onMessage.addListener(message => {
  if (message?.type === "cdm_popup_state" && message.download) {
    const id = String(message.download.id);
    downloads = [...downloads.filter(row => String(row.id) !== id), message.download];
    renderDownloads();
  } else if (message?.type === "cdm_popup_list_state" && Array.isArray(message.downloads)) {
    downloads = message.downloads;
    renderDownloads();
  }
});
Promise.allSettled([refreshDownloads(), refreshMedia(), refreshSite()]);
