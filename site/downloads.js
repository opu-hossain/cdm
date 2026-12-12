const repository = 'opu-hossain/cdm';
const releasesUrl = `https://github.com/${repository}/releases`;
const apiUrl = `https://api.github.com/repos/${repository}/releases`;

const packages = {
  appimage: { label: 'AppImage', pattern: /^cdm-.+-linux-(?:x86_64|amd64)\.AppImage$/ },
  deb: { label: 'DEB', pattern: /^cdm-.+-linux-(?:x86_64|amd64)\.deb$/ },
  rpm: { label: 'RPM', pattern: /^cdm-.+-linux-(?:x86_64|amd64)\.rpm$/ },
  arch: { label: 'Arch package', pattern: /^cdm-.+-linux-(?:x86_64|amd64)\.pkg\.tar\.zst$/ },
  tar: { label: 'portable archive', pattern: /^cdm-.+-linux-(?:x86_64|amd64)\.tar\.gz$/ },
};

function detectPlatform(browser, hints) {
  const agent = browser.userAgent.toLowerCase();
  const platform = (hints?.platform || browser.userAgentData?.platform || browser.platform || '').toLowerCase();
  const identity = `${platform} ${agent}`;
  if (hints?.mobile || browser.userAgentData?.mobile || /android|iphone|ipad|ipod|windows phone/.test(identity) ||
      (platform === 'macintel' && browser.maxTouchPoints > 1)) return { os: 'mobile' };
  if (/cros|chrome\s?os/.test(identity)) return { os: 'ChromeOS' };
  if (/windows|^win/.test(identity)) return { os: 'Windows' };
  if (/mac os|macos|^mac/.test(identity)) return { os: 'macOS' };
  if (!identity.includes('linux')) return { os: 'unknown' };

  const arch = hints?.architecture;
  const x86_64 = arch && hints.bitness ? arch === 'x86' && hints.bitness === '64' :
    (!arch || arch === 'x86') && /\b(?:x86_64|x64|amd64)\b/.test(identity) && !/\b(?:aarch64|arm\w*)\b/.test(identity);
  let format = 'appimage';
  if (/\b(?:ubuntu|debian|linux mint)\b/.test(agent)) format = 'deb';
  if (/\b(?:fedora|rhel|red hat)\b/.test(agent)) format = 'rpm';
  if (/\b(?:arch linux|archlinux)\b/.test(agent)) format = 'arch';
  return { os: 'Linux', x86_64, format };
}

async function clientPlatform() {
  try {
    const hints = await navigator.userAgentData?.getHighEntropyValues?.(['architecture', 'bitness']);
    return detectPlatform(navigator, hints);
  } catch {
    return detectPlatform(navigator);
  }
}

function assetFor(release, matches) {
  return release.assets.find((asset) => {
    if (asset?.state !== 'uploaded' || typeof asset.name !== 'string' || !matches(asset.name)) return false;
    const expected = `${releasesUrl}/download/${encodeURIComponent(release.tag_name)}/${encodeURIComponent(asset.name)}`;
    return asset.browser_download_url === expected;
  });
}

function readRelease(release) {
  if (release?.draft || typeof release?.tag_name !== 'string' ||
      !/^v\d+\.\d+\.\d+(?:-[a-z0-9.-]+)?$/i.test(release.tag_name) || !Array.isArray(release.assets)) return null;

  const assets = Object.fromEntries(Object.entries(packages).map(([format, pkg]) => [format,
    assetFor(release, (name) => pkg.pattern.test(name)),
  ]));
  if (!Object.values(assets).some(Boolean)) return null;
  return {
    tag: release.tag_name,
    url: `${releasesUrl}/tag/${release.tag_name}`,
    assets,
    checksums: assetFor(release, (name) => name === 'SHA256SUMS.txt'),
  };
}

function firstUsableRelease(entries) {
  if (!Array.isArray(entries)) return null;
  for (const entry of entries) {
    const release = readRelease(entry);
    if (release) return release;
  }
  return null;
}

async function loadLiveRelease() {
  try {
    const signal = AbortSignal.timeout(4500);
    const latest = await fetch(`${apiUrl}/latest`, { signal });
    if (latest.ok) {
      const release = readRelease(await latest.json());
      if (release) return release;
    } else if (latest.status !== 404) {
      return null;
    }
    // GitHub's latest endpoint can omit releases marked as prereleases.
    const recent = await fetch(`${apiUrl}?per_page=10`, { signal });
    return recent.ok ? firstUsableRelease(await recent.json()) : null;
  } catch {
    return null;
  }
}

async function loadRelease() {
  const live = await loadLiveRelease();
  if (live) return live;
  try {
    const snapshot = await fetch(new URL('release.json', import.meta.url), { signal: AbortSignal.timeout(2500) });
    return snapshot.ok ? firstUsableRelease(await snapshot.json()) : null;
  } catch {
    return null;
  }
}

function renderPrimary(platform, release) {
  const link = document.querySelector('#primary-download');
  const label = document.querySelector('#primary-label');
  const note = document.querySelector('#platform-note');
  const icon = link.querySelector('.download-icon');
  link.href = '#downloads';
  icon.textContent = '↘';
  if (platform.os === 'Windows' || platform.os === 'macOS') {
    link.href = '#roadmap';
    label.textContent = `${platform.os} roadmap`;
    note.textContent = `Linux available · ${platform.os} planned`;
    return;
  }
  if (platform.os !== 'Linux' || !platform.x86_64) {
    label.textContent = 'Browse Linux packages';
    note.textContent = platform.os === 'Linux' ? 'Packages require x86-64 Linux' : 'Available for Linux · x86-64';
    return;
  }
  label.textContent = 'Download for Linux';
  note.textContent = 'Linux · x86-64';
  if (!release) return;

  const format = [platform.format, 'appimage', 'tar'].find((entry) => release.assets[entry]);
  if (!format) return;
  link.href = release.assets[format].browser_download_url;
  label.textContent = `Download ${packages[format].label}`;
  icon.textContent = '↓';
}

function renderRelease(release) {
  const status = document.querySelector('#release-status');
  if (!release) {
    status.textContent = 'Live release details are unavailable. Open GitHub Releases to find the packages.';
    return;
  }
  const version = document.querySelector('#release-version');
  version.textContent = `${release.tag} ↗`;
  version.href = release.url;
  document.querySelector('#release-notes').href = release.url;
  const checksums = document.querySelector('#checksums');
  checksums.href = release.checksums?.browser_download_url ?? release.url;
  if (release.checksums) checksums.textContent = 'SHA-256 checksums ↗';
  status.textContent = `${release.tag} packages download directly from GitHub.`;

  for (const row of document.querySelectorAll('[data-package]')) {
    const format = row.dataset.package;
    const asset = release.assets[format];
    const link = row.querySelector('a');
    if (!asset) {
      link.href = release.url;
      row.querySelector('small').textContent = 'Unavailable in this release';
      continue;
    }
    link.href = asset.browser_download_url;
    link.setAttribute('aria-label', `Download ${packages[format].label} for Linux x86-64`);
    const size = asset.size > 0 ? ` · ${(asset.size / 1024 ** 2).toFixed(1)} MiB` : '';
    row.querySelector('small').append(size);
    link.textContent = 'Download ↓';
  }
}

renderPrimary(detectPlatform(navigator), null);
const [platform, release] = await Promise.all([clientPlatform(), loadRelease()]);
renderRelease(release);
renderPrimary(platform, release);
