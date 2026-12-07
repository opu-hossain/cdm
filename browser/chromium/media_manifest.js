// Bounded, metadata-only HLS/DASH inspection. Manifest bytes and signed media
// URLs never leave the caller's memory; public track records contain no URLs.
globalThis.CdmMediaManifest = (() => {
  const MAX_BYTES = 1024 * 1024;
  const LIMITS = Object.freeze({video: 32, audio: 16, subtitle: 16});

  function text(value, limit = 256) {
    return typeof value === "string" && !/[\r\n\0]/.test(value) &&
      new TextEncoder().encode(value).length <= limit ? value : "";
  }

  function integer(value, maximum = Number.MAX_SAFE_INTEGER) {
    const number = typeof value === "number" ? value : Number(value);
    return Number.isSafeInteger(number) && number >= 0 && number <= maximum ? number : 0;
  }

  function cleanFilename(value) {
    if (typeof value !== "string" || /[\r\n\0]/.test(value)) return "";
    let name = value.trim().split(/[\\/]/).pop() || "";
    name = [...name].filter(character => {
      const code = character.codePointAt(0);
      return code > 31 && code !== 127;
    }).join("").trim();
    if (!name || name === "." || name === "..") return "";
    while (new TextEncoder().encode(name).length > 511)
      name = [...name].slice(0, -1).join("");
    return name;
  }

  function contentDispositionFilename(headers = []) {
    const value = headers.find(header =>
      String(header.name || "").toLowerCase() === "content-disposition")?.value;
    if (typeof value !== "string" || value.length > 8192) return "";
    // RFC 5987 takes precedence. Only UTF-8 is accepted; malformed encodings
    // fail closed instead of turning percent bytes into a misleading filename.
    const extended = /(?:^|;)\s*filename\*\s*=\s*(?:UTF-8|utf-8)'[^']*'((?:[^;\\]|\\.)*)/.exec(value);
    if (extended) {
      try { return cleanFilename(decodeURIComponent(extended[1].trim())); }
      catch (_) { return ""; }
    }
    const quoted = /(?:^|;)\s*filename\s*=\s*"((?:[^"\\]|\\.)*)"/.exec(value);
    if (quoted) return cleanFilename(quoted[1].replace(/\\(.)/g, "$1"));
    const plain = /(?:^|;)\s*filename\s*=\s*([^;]*)/.exec(value);
    return plain ? cleanFilename(plain[1].trim()) : "";
  }

  function responseFilename(url, headers = []) {
    const disposition = contentDispositionFilename(headers);
    if (disposition) return disposition;
    try {
      const name = new URL(url).pathname.split("/").pop() || "";
      try { return cleanFilename(decodeURIComponent(name)); }
      catch (_) { return cleanFilename(name); }
    } catch (_) { return ""; }
  }

  function responseSize(kind, status, headers = []) {
    if (kind !== "video") return 0;
    if (status === 206) {
      const value = headers.find(header =>
        String(header.name || "").toLowerCase() === "content-range")?.value || "";
      const match = /^bytes\s+([0-9]+)-([0-9]+)\/([0-9]+)$/i.exec(value.trim());
      if (!match) return 0;
      const start = integer(match[1]), end = integer(match[2]), total = integer(match[3]);
      return total > 0 && start <= end && end < total ? total : 0;
    }
    if (status !== 200) return 0;
    const value = headers.find(header =>
      String(header.name || "").toLowerCase() === "content-length")?.value || "";
    return /^[0-9]+$/.test(value.trim()) ? integer(value) : 0;
  }

  function attributes(line) {
    const result = Object.create(null);
    const pattern = /([A-Z0-9-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^,\s>]+))/gi;
    for (let match; (match = pattern.exec(line));)
      result[match[1].toUpperCase()] = match[2] ?? match[3] ?? match[4] ?? "";
    return result;
  }

  function quality(width, height, bandwidth) {
    if (height) return `${height}p`;
    if (width) return `${width}px wide`;
    return bandwidth ? `${Math.round(bandwidth / 1000)} kbps` : "Automatic";
  }

  function boundedPush(tracks, type, track) {
    if (tracks[type].length >= LIMITS[type]) return;
    tracks[type].push(track);
  }

  function inspectHls(source) {
    const lines = source.replace(/^\uFEFF/, "").split(/\r?\n/);
    const tracks = {video: [], audio: [], subtitle: []};
    let isManifest = false, pendingVideo = null, encrypted = false;
    for (const raw of lines) {
      const line = raw.trim();
      if (!line) continue;
      if (line === "#EXTM3U") { isManifest = true; continue; }
      if (line.startsWith("#EXT-X-KEY:") && !/METHOD=NONE/i.test(line)) encrypted = true;
      if (line.startsWith("#EXT-X-SESSION-KEY:") && !/METHOD=NONE/i.test(line)) encrypted = true;
      if (line.startsWith("#EXT-X-STREAM-INF:")) {
        const attr = attributes(line.slice(line.indexOf(":") + 1));
        const bandwidth = integer(attr.BANDWIDTH);
        const resolution = /^([0-9]+)x([0-9]+)$/i.exec(attr.RESOLUTION || "");
        pendingVideo = {bandwidth, width: integer(resolution?.[1] || ""),
          height: integer(resolution?.[2] || ""), codecs: text(attr.CODECS || "", 256)};
        continue;
      }
      if (line.startsWith("#EXT-X-MEDIA:")) {
        const attr = attributes(line.slice(line.indexOf(":") + 1));
        const type = attr.TYPE === "AUDIO" ? "audio" :
          attr.TYPE === "SUBTITLES" ? "subtitle" : "";
        if (!type || !attr.URI) continue;
        const ordinal = tracks[type].length;
        boundedPush(tracks, type, {id: `${type === "audio" ? "a" : "s"}${ordinal}`,
          ordinal, name: text(attr.NAME || "", 128), language: text(attr.LANGUAGE || "", 32),
          channels: text(attr.CHANNELS || "", 32), group: text(attr["GROUP-ID"] || "", 128),
          isDefault: attr.DEFAULT === "YES"});
        continue;
      }
      if (line.startsWith("#")) continue;
      if (pendingVideo) {
        const ordinal = tracks.video.length;
        const track = {id: `v${ordinal}.${pendingVideo.bandwidth}`, ordinal,
          ...pendingVideo};
        track.quality = quality(track.width, track.height, track.bandwidth);
        boundedPush(tracks, "video", track);
        pendingVideo = null;
      }
    }
    if (!isManifest) return {supported: false, reason: "Not an HLS playlist", tracks};
    if (encrypted) return {supported: false, reason: "Encrypted HLS is unsupported", tracks};
    return {supported: true, reason: "", tracks, kind: "hls"};
  }

  function decodeXml(value) {
    return String(value || "").replace(/&(#x[0-9a-f]+|#[0-9]+|amp|lt|gt|quot|apos);/gi,
      (entity, code) => {
        if (code === "amp") return "&";
        if (code === "lt") return "<";
        if (code === "gt") return ">";
        if (code === "quot") return '"';
        if (code === "apos") return "'";
        const number = code[1].toLowerCase() === "x"
          ? parseInt(code.slice(2), 16) : parseInt(code.slice(1), 10);
        return Number.isInteger(number) && number > 31 && number <= 0x10ffff
          ? String.fromCodePoint(number) : entity;
      });
  }

  function xmlAttributes(tag) {
    const result = Object.create(null);
    const pattern = /([A-Za-z_:][A-Za-z0-9_.:-]*)\s*=\s*(?:"([^"]*)"|'([^']*)')/g;
    for (let match; (match = pattern.exec(tag));)
      result[match[1]] = decodeXml(match[2] ?? match[3] ?? "");
    return result;
  }

  function inspectDash(source) {
    if (!/<MPD(?:\s|>)/i.test(source))
      return {supported: false, reason: "Not a DASH manifest",
        tracks: {video: [], audio: [], subtitle: []}};
    const tracks = {video: [], audio: [], subtitle: []};
    try {
      const adaptationPattern = /<AdaptationSet\b[^>]*>[\s\S]*?<\/AdaptationSet\s*>/gi;
      const adaptations = source.match(adaptationPattern) || [];
      for (const adaptation of adaptations) {
        if (/<ContentProtection\b/i.test(adaptation)) continue;
        const setTag = /^<AdaptationSet\b[^>]*>/i.exec(adaptation)?.[0] || "";
        const set = xmlAttributes(setTag);
        const representations = adaptation.match(/<Representation\b[^>]*(?:\/>|>[\s\S]*?<\/Representation\s*>)/gi) || [];
        for (const representation of representations) {
          const attr = {...set, ...xmlAttributes(/^<Representation\b[^>]*>/i.exec(representation)?.[0] || "")};
          const mime = String(attr.mimeType || "").toLowerCase();
          const contentType = String(attr.contentType || "").toLowerCase();
          const type = contentType === "video" || mime.startsWith("video/") ? "video" :
            contentType === "audio" || mime.startsWith("audio/") ? "audio" :
            contentType === "text" || mime.startsWith("text/") ||
              /ttml|webvtt|srt|subtitle/.test(mime) ? "subtitle" : "";
          if (!type || tracks[type].length >= LIMITS[type]) continue;
          // A representation without any address/segment mechanism cannot be
          // promised as downloadable by the native engine.
          if (!/<BaseURL\b|<SegmentTemplate\b|<SegmentList\b/i.test(representation) &&
              !/<BaseURL\b|<SegmentTemplate\b|<SegmentList\b/i.test(setTag) &&
              !/<BaseURL\b|<SegmentTemplate\b|<SegmentList\b/i.test(adaptation)) continue;
          const ordinal = tracks[type].length;
          const bandwidth = integer(attr.bandwidth);
          if (type === "video") {
            const width = integer(attr.width), height = integer(attr.height);
            boundedPush(tracks, type, {id: `v${ordinal}.${bandwidth}`, ordinal, bandwidth,
              width, height, quality: quality(width, height, bandwidth),
              codecs: text(attr.codecs || "", 256)});
          } else {
            boundedPush(tracks, type, {id: `${type === "audio" ? "a" : "s"}${ordinal}`,
              ordinal, name: text(attr.name || attr.label || "", 128),
              language: text(attr.lang || "", 32), channels: text(attr.audioSamplingRate || "", 32),
              isDefault: String(attr.default || "").toLowerCase() === "true"});
          }
        }
      }
    } catch (_) {
      return {supported: false, reason: "Malformed DASH manifest", tracks};
    }
    const supported = tracks.video.length + tracks.audio.length + tracks.subtitle.length > 0;
    return {supported, reason: supported ? "" : "No supported DASH representations",
      tracks, kind: "dash"};
  }

  function inspect(kind, bytes) {
    if (!(bytes instanceof Uint8Array) || bytes.length > MAX_BYTES)
      return {supported: false, reason: "Manifest exceeds the inspection limit",
        tracks: {video: [], audio: [], subtitle: []}};
    let source;
    try { source = new TextDecoder("utf-8", {fatal: true}).decode(bytes); }
    catch (_) { return {supported: false, reason: "Manifest is not UTF-8",
      tracks: {video: [], audio: [], subtitle: []}}; }
    if (new TextEncoder().encode(source).length > MAX_BYTES)
      return {supported: false, reason: "Manifest exceeds the inspection limit",
        tracks: {video: [], audio: [], subtitle: []}};
    return kind === "hls" ? inspectHls(source) : kind === "dash" ? inspectDash(source) :
      {supported: false, reason: "Unsupported manifest", tracks: {video: [], audio: [], subtitle: []}};
  }

  function validSelection(candidate, selection) {
    const result = {video: "", audio: "", subtitle: ""};
    if (selection === undefined || selection === null) return result;
    if (!candidate || !["hls", "dash"].includes(candidate.kind) ||
        !selection || typeof selection !== "object" || Array.isArray(selection)) return null;
    for (const type of Object.keys(result)) {
      const id = selection[type] === undefined ? "" : selection[type];
      if (typeof id !== "string" || id.length > 64) return null;
      if (id && !candidate.tracks?.[type]?.some(track => track.id === id)) return null;
      result[type] = id;
    }
    return result;
  }

  return Object.freeze({MAX_BYTES, LIMITS, inspect, contentDispositionFilename,
    responseFilename, responseSize, validSelection, cleanFilename});
})();
