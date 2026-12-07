const api = typeof browser !== "undefined" ? browser : chrome;
const mediaNode = document.getElementById("media");
let media = [];
const send = message => api.runtime.sendMessage(message);
const bytes = value => !Number.isSafeInteger(value) || value <= 0 ? "unknown" :
  value >= 1048576 ? `${(value / 1048576).toFixed(1)} MB` : `${(value / 1024).toFixed(1)} KB`;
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
Promise.allSettled([refreshMedia(), refreshSite()]);
