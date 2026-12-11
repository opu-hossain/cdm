# Versioning and update architecture

Status: implemented through Phase 7, 2026-12-04. This document
records what the project does today, how established open-source projects handle
the same problems, and the architecture and phased plan for versioning and
updates.

Implementation status: Phases 0–7 are implemented at the repository level.
Phases 0–6 cover the version service, changelog, update core, daemon/IPC/GUI,
verified apply/rollback, distribution channels, and Windows/macOS groundwork.
Phase 7 adds release-tag signature verification with a key-rotation runbook,
required signing for stable tags, a CycloneDX SBOM, GitHub build provenance,
reproducible-build flags and a two-pass check, a manifest `kill_switch` for
release-wide pauses, staged `rollout` controls, Dependabot configuration, a
security-response process, and the two-minor-line deprecation policy that
produces `min_supported` automatically. Native Windows and macOS runtime
acceptance is still
blocked on the platform port (`docs/platform-port.md` is design-only); Phase 6
landed the manifest/install-source vocabulary, adapter sources, packaging
definitions, and the appcast generator so the server side does not change when
the port arrives. `scripts/version.py`
is the only reader of `.release.toml`, `cdm --version`/`cdm-gui --version`
report SemVer, and both browser manifests carry a numeric RC component.
A release bump snapshots the curated `[Unreleased]` section in `CHANGELOG.md`.
The release workflow generates the GitHub release body from the commits since
the previous tag on the first-parent history with `scripts/release-commits.py`.
`scripts/gen-update-manifest.py` emits schema-validated update manifests for
the release assets. `src/update/` now provides SemVer ordering, manifest
validation, the conditional GET checker, policy decisions, the atomic update
state file, and a shared status/check service; `cdm update status|check`
reports the install source and release feed. The daemon owns periodic checks on
a dedicated thread, publishes `MSG_UPDATE_STATUS_V1`/`MSG_UPDATE_CHECK_V1` and
the `MSG_UPDATE_AVAILABLE_V1` event over IPC v19, and notifies at most once per
version. Background checks run only for package-managed and self-managed
installs; source checkouts and unknown installs use manual/git guidance, which
also keeps the test suite fully offline. The Rust GUI shows a dismissible banner
and a Settings → Updates section, and never performs network I/O itself.
Phase 4 adds verified staging and activation for self-managed installs:
`cdm update download` streams the asset with the same HTTPS/same-host redirect
policy as the checker and verifies size, SHA-256, and an optional Ed25519
signature; `cdm update apply` extracts a tar/tar.gz into a versioned bundle
with a strict path allowlist and swaps the `current` symlink atomically;
`cdm update rollback` returns to the retained version. AppImage installs are
replaced by rename with a `.previous` copy. Package-managed installs and source
builds are refused with the exact manager/git command. A detached restart
helper (`cdm update-helper`, or `cdm update apply --restart`) restarts the
daemon after the swap. The GUI Install action and the reserved IPC
download/apply messages are still not wired, so `can_apply` remains false in
the status JSON.
Phase 5 adds the real distribution channels: the release workflow now publishes
the Arch package, a portable tarball built in the self-update layout, an
AppImage, `install.sh`, and the update manifests; `packaging/aur/cdm-bin`
tracks the binary Arch release; `packaging/apt` builds a signed static APT
repository; `packaging/fedora` carries a COPR spec; and `packaging/flatpak`
contains the sandboxed desktop manifest. The publish jobs that need external
credentials (AUR, COPR, APT signing) are gated on repository secrets and are
no-ops until those are configured.
Phase 6 adds the Windows and macOS groundwork: the manifest selector now ranks
assets by OS, architecture (with a `universal` fallback), and a per-platform
format preference; install-source detection understands `msi`, `winget`, `pkg`,
`brew`, and `app-bundle`; `src/platform/update_windows.c` and
`src/platform/update_macos.c` provide the platform primitives; `packaging/windows`
defines a per-user MSI and winget manifests; `packaging/macos` defines the app
bundle, pkg, signing, and notarization flow; and `scripts/gen-appcast.py`
derives a Sparkle feed from the same update manifest. The Windows/macOS builds,
Authenticode/notarization, and native install/upgrade/uninstall gates remain
unverified until the port and native runners exist.
Phase 7 makes the release and update path auditable: `scripts/verify-release-tag.py`
checks annotated tags and requires a verifiable signature for stable releases;
`docs/key-rotation.md` is the rotation and revocation runbook;
`scripts/gen-sbom.py` emits a deterministic CycloneDX SBOM that the workflow
checksums and attests along with the packages; `DOWNLOADMGR_REPRODUCIBLE_BUILD`
plus `SOURCE_DATE_EPOCH` and `scripts/check-reproducible-build.sh` cover binary
reproducibility; the manifest schema gains `kill_switch` while `rollout` is
wired through the workflow dispatch inputs; `.github/dependabot.yml` and the
security-response policy automate dependency review; and
`docs/deprecation-policy.md` fixes the two-minor-line window that
`scripts/version.py` and the manifest generator encode as `min_supported`.
Sections 1–2 describe the
state before Phases 0 and 1 and are kept for context.

Related: [`.release.toml`](../.release.toml), [`scripts/cdm-release`](../scripts/cdm-release),
[`scripts/sync-release-version.py`](../scripts/sync-release-version.py),
[`scripts/verify-release-tag.py`](../scripts/verify-release-tag.py),
[`scripts/gen-sbom.py`](../scripts/gen-sbom.py),
[`scripts/check-reproducible-build.sh`](../scripts/check-reproducible-build.sh),
[`install.sh`](../install.sh), [`packaging/`](../packaging),
[`scripts/gen-appcast.py`](../scripts/gen-appcast.py),
[`CMakeLists.txt`](../CMakeLists.txt), [`.github/workflows/release.yml`](../.github/workflows/release.yml),
[`.github/dependabot.yml`](../.github/dependabot.yml),
[`docs/config.md`](config.md), [`docs/ipc.md`](ipc.md), [`docs/platform-port.md`](platform-port.md),
[`docs/key-rotation.md`](key-rotation.md), [`docs/security-response.md`](security-response.md),
[`docs/deprecation-policy.md`](deprecation-policy.md),
[`docs/reproducible-builds.md`](reproducible-builds.md),
[`docs/RELEASE_CHECKLIST.md`](RELEASE_CHECKLIST.md).

---

## 0. Short answer

**Versioning: the intent is good, the implementation is not yet good.**

The project already has the most important ingredient: one release metadata
file (`.release.toml`) and a tag-triggered, main-branch-guarded release
pipeline. That is better than most young projects. The weakness is that the
same file is parsed by five different programs with five different rules, the
product version is conflated with package-manager version syntax, two components
(`cdm-gui`, the browser extensions) are not really on the same version line, and
the release notes/checklist are mutated by every bump. It is a *single-source
intent* without a *single-source implementation*.

**Updates: there is no mechanism at all.**

A user who installs a GitHub release `.deb`/`.rpm` never learns that a new
release exists. Distro users can only update if cdm ever enters a distro
repository (it has not); Arch users must rebuild from the in-repo PKGBUILD.
That is the largest product gap, and it cannot be fixed by "add an auto-updater"
alone: cdm is a daemon + CLI + GUI + native host + browser extensions, so the
update design must decide *who owns each component* on each install class.

**Recommended direction:**

1. One version service (Python script, because every build already requires
   Python) that emits C, Rust, JSON, and package-manager encodings. Remove all
   other parsers.
2. Separate three version domains: **product version** (SemVer), **package
   version** (ecosystem-native), and **protocol/schema versions** (IPC, DB,
   config, JSON export). They already exist; make the separation explicit.
3. Add a signed, static **update manifest** and a small, platform-neutral
   `src/update/` module in the daemon.
4. **Never self-update a package-managed install.** Detect the install source
   and either point at the package manager or use the self-update path for
   portable/AppImage/tarball installs.
5. Ship through real channels (distro repos, AUR, Flatpak) so most users update
   with the OS, and reserve in-app updates for self-managed installs.

---

## 1. What the project does today

### 1.1 Release metadata

[`.release.toml`](../.release.toml) is the declared source of truth:

```toml
channel = "rc"      # "rc" or "stable"
version = "0.3.1"   # base MAJOR.MINOR.PATCH
rc = 1              # pre-release number when channel = "rc"
publish = true      # gate for the release workflow
```

The resolved values are:

| Context | Value for the current tree | Why |
| --- | --- | --- |
| Git tag / GitHub release | `v0.3.1-rc1` | SemVer-like, human-facing |
| Runtime `CDM_VERSION` | `0.3.1~rc1` | `~` is a Debian/RPM ordering operator, not SemVer |
| DEB/RPM package version | `0.3.1~rc1` | sorts before `0.3.1` in apt/dnf |
| Arch `pkgver` | `0.3.1rc1` | pacman's own pre-release convention |
| Browser extension `version` | `0.3.1` | Chrome/Firefox allow only numeric components |
| `cdm-gui` crate version | `0.1.0` | **not synced**; only the displayed string is overridden |

### 1.2 Who parses or writes the version

| Location | Mechanism | What it produces |
| --- | --- | --- |
| `src/persistence` | — | DB `PRAGMA user_version` (currently 13) |
| `src/platform/ipc_protocol.h` | `#define IPC_PROTOCOL_VERSION` | IPC wire version (currently 18) |
| `config/schema.toml` | `config_version = 2` | config file schema |
| `CMakeLists.txt:432-481` | CMake regex over `.release.toml` | `CDM_VERSION`, CPack version/filename |
| `scripts/cdm-release:24-49` | Bash `grep`/`sed` over `.release.toml` | tag, package version, file stem |
| `scripts/sync-release-version.py:42-114` | Python regex | rewrites `.release.toml`, PKGBUILD, both browser manifests, README, CONTRIBUTING, release notes, checklist |
| `cdm-gui/build.rs:15-33` | Rust line parser over `../.release.toml` | `CDM_VERSION` compile-time env |
| `.github/workflows/release.yml:58-105` | inline Python regex | tag validation and publish version |
| `tests/test_release_bump.py` | Python regex | consistency test for a subset of files |

That is **five independent parsers** of the same file (CMake, Bash, Python bump,
Rust build script, workflow Python) plus a test that re-implements the rules.

### 1.3 Release flow

1. `./scripts/cdm-release bump ...` updates the metadata and checked-in
   references.
2. The maintainer commits, ensures the tree is clean, is on `main`, and matches
   `origin/main`.
3. `./scripts/cdm-release tag` creates an annotated tag and pushes it.
4. The `Release` workflow validates that the tag matches `.release.toml`, that
   the commit is an ancestor of `origin/main`, and that `publish = true`.
5. `build-deb` and `build-rpm` build and test, rename assets, and upload them.
   The Arch package is built in CI as a dry run but **is not published**.
6. `publish` writes `SHA256SUMS.txt`, optionally signs it with cosign if the
   repository secrets exist, and creates/updates the GitHub release.

CI also runs `tests/test_release_bump.py` and rejects a dirty tree or stray
packaging files.

### 1.4 What does not exist

- No `CHANGELOG.md` (only a draft `docs/RELEASE_NOTES.md` with "Unreleased"
  sections).
- No `cdm --version`; the version is only visible through `cdm doctor`.
- No update check, update manifest, notification, download, apply, or rollback.
- No install-source detection, so a future updater cannot tell apt from a
  portable tarball.
- No published Arch package, Flatpak, AppImage, distro repository, Homebrew,
  winget, MSI, or DMG.
- No signed tags or signed release artifacts by default (cosign is optional).
- No build commit/date in the reported version.
- No version comparison function anywhere, so "is this newer?" has no single
  answer.

---

## 2. Assessment

### 2.1 Strengths

1. **One declared source of truth.** `.release.toml` is easy to read and easy to
   change in review.
2. **Tag is the release event.** A push of `v*` triggers the pipeline; the tag
   is validated against the metadata and `main`. This is the right shape.
3. **Pre-release support.** The `rc`/`stable` channel model already exists, and
   package versions sort correctly (`~rc` before final).
4. **CI consistency test.** `tests/test_release_bump.py` prevents some drift.
5. **Supply-chain baseline.** SHA-256 sums are generated and verified; cosign
   signing is wired in when keys are present.
6. **Protocol versions are separate.** IPC, DB, and config already carry their
   own version numbers, which is exactly what a mature project needs.

### 2.2 Defects

| # | Defect | Evidence | Consequence |
| --- | --- | --- | --- |
| V1 | Five parsers of `.release.toml` | CMake, Bash, Python, Rust, workflow | A rule change silently diverges; the tag validation can disagree with the build |
| V2 | Runtime version uses `~rc1` | `CMakeLists.txt:454`, `cdm-gui/build.rs:27` | `cdm doctor` reports a Debian operator, not a SemVer string; third-party tooling cannot parse it |
| V3 | `cdm-gui` crate version is `0.1.0` | `cdm-gui/Cargo.toml:3` | Cargo metadata, SBOMs, and crash reports disagree with the product version |
| V4 | Browser manifests drop the RC | `browser/*/manifest.json` contain `0.3.1` | Two RCs of the same base are indistinguishable to Chrome/Firefox; store updates and "already installed" checks are ambiguous |
| V5 | Bump rewrites historical docs | `sync-release-version.py:97-114` replaces the old tag everywhere in `docs/RELEASE_NOTES.md` | Past release notes can be rewritten; merge conflicts on every bump |
| V6 | No changelog | `docs/RELEASE_NOTES.md` is a draft with "Unreleased" headings | Users cannot see what changed; release notes are not tied to tags |
| V7 | No install-source model | no `install_source` code | Any self-updater would either fail on `/usr` or corrupt package-manager ownership |
| V8 | Arch is built but not shipped | `release.yml:335` uploads only `*.deb`, `*.rpm` | Arch users have no binary update path; `sha256sums=('SKIP')` in the repo |
| V9 | No version comparison | no semver compare module | Update logic would be ad hoc and untestable |
| V10 | No `--version` | `src/main.c` has no version flag | Support and bug reports cannot identify the build |
| V11 | Version semantics for `0.x` are undefined | project is at `0.3.1` | "Major" is meaningless for end users; no policy for breaking changes |
| V12 | No signed tag | `git tag -a` only | The release chain trusts GitHub and the maintainer's account, not a signing key |

### 2.3 Verdict

| Area | Grade | Comment |
| --- | --- | --- |
| Source-of-truth intent | A | Correct file, correct tag-driven flow |
| Implementation consistency | C | Five parsers, unsynced Cargo version, RC dropped from extensions |
| Ecosystem version mapping | C+ | Correct `~rc`/`rc` ideas, wrong runtime string and no Chromium mapping |
| Changelog/release notes | D | Draft notes, rewritten by bumps, no generation |
| Distribution | D | GitHub `.deb`/`.rpm` only; no repo, AUR, Flatpak, AppImage |
| Update mechanism | F | Does not exist |

This is a reasonable foundation, not a finished versioning architecture. The
next section describes what "finished" looks like in projects that have solved
it.

---

## 3. How professional open-source projects do it

### 3.1 Version scheme

- **SemVer 2.0** is the default for anything with a public API or stable
  behaviour: `MAJOR.MINOR.PATCH[-prerelease][+build]`. `0.y.z` explicitly means
  "not yet stable"; projects that stay at `0.x` for years must still define
  what a breaking change is for their users (CLI flags, config keys, output
  formats, IPC/DB compatibility).
- **CalVer** (`YYYY.MM`, `YYYY.MM.DD`) fits date-driven products with no stable
  API. Not a good fit for cdm, which has a CLI, config, IPC, and database.
- **Ecosystem syntax is a translation, not a second truth.** Debian/RPM sort
  pre-releases with `~`; Arch uses `rc`; Python uses PEP 440 (`0.3.1rc1`);
  Chromium requires 1–4 dot-separated integers. Mature projects keep one
  canonical SemVer string and generate each ecosystem's form.
- **Build metadata** (`+git.<sha>`) is reported but never used for ordering.

### 3.2 The three version domains

Professional projects deliberately separate these:

| Domain | Example in cdm | Changes when | Compared by |
| --- | --- | --- | --- |
| **Product version** | `0.3.1-rc1` | A user-visible release | Update checker |
| **Package version** | `0.3.1~rc1` / `0.3.1rc1` | Packaging only | apt/dnf/pacman |
| **Interface versions** | IPC 18, DB 13, config 2, JSON export 1 | Wire or schema change | Runtime negotiation and migrations |

Confusing the first two is the most common mistake; confusing the third with
either is what causes broken upgrades. cdm already keeps the third domain
separate in code; the documentation and the runtime string should say so.

### 3.3 Release automation

Common patterns:

- **Tag-driven, immutable releases.** Annotated (ideally signed) tag on a commit
  that passed CI. The tag is the release identity; the branch is not.
- **Generated version headers.** One script or build step emits the version for
  every language. Projects avoid hand-editing `Cargo.toml`, `CMakeLists.txt`,
  and manifests in the same commit.
- **Changelog from commits.** Conventional Commits + `release-please`,
  `semantic-release`, `git-cliff`, or `goreleaser`. The changelog is generated
  and committed; release notes are a curated subset.
- **Release branches.** `main` is the next release; a maintenance branch can
  ship patch releases without pulling in new features.
- **Gated publishing.** A `publish`/`dry-run` flag, protected tags, environment
  approvals, and required checks.
- **Reproducible outputs and provenance.** SBOM, SLSA provenance, checksums,
  and signatures are produced by CI, not by hand.

### 3.4 Channels and distribution

- **Stable / beta / nightly** channels are first-class, not just a suffix.
  Users opt in; the updater reads a per-channel feed.
- **Package-manager ownership is respected.** apt/dnf/pacman/Flatpak/Snap/Store
  installs update through the platform. A desktop app must not overwrite files
  the package manager owns.
- **Self-managed installs** (AppImage, tarball, portable, DMG, MSI) get an
  in-app updater.
- **Multiple channels per platform** is normal: GitHub Releases for direct
  downloads, AUR for Arch, Flathub for sandboxed desktop, COPR/OBS for
  Fedora/openSUSE, a signed apt repository for Debian/Ubuntu, Homebrew/winget
  for developer-friendly installs.

### 3.5 Update frameworks and feeds

| Approach | Platform | Strengths | Limits |
| --- | --- | --- | --- |
| **Sparkle 2** appcast | macOS | Native UX, EdDSA signatures, delta support | macOS only |
| **WinSparkle** appcast | Windows | Small C DLL, same feed/signing model as Sparkle | Windows only, no deltas |
| **Velopack** | Windows/macOS/Linux | Cross-platform, delta packages, one CLI, static hosting | Opinionated installer; replaces packaging; first Linux update is full |
| **Omaha** | Windows | Google-scale staged rollout | Heavy, Windows-centric |
| **TUF** | Any | Key rotation, rollback/freeze protection, delegated trust | Metadata service to operate; overkill for a small app |
| **Distro/Flatpak updater** | Linux | OS-integrated, no app code | Only for package-managed installs |

The pragmatic cdm choice is **a signed static JSON manifest plus platform
adapters**, not a framework dependency. On Linux the self-managed path can
replace an AppImage or a versioned directory; on Windows/macOS the same manifest
can later feed a native helper (Velopack or Sparkle/WinSparkle) without changing
the server side.

### 3.6 What "good" looks like

A mature project can answer these questions mechanically:

1. What exact version is running, including commit and channel? (`--version`)
2. Is a newer version available for my channel, OS, and CPU? (signed manifest)
3. Who owns my installation, and therefore who updates it? (install source)
4. What changed, and is it safe? (changelog, `min_supported`, notes)
5. Can the update be verified, applied, and rolled back? (signature, atomic
   swap, previous version retained)

---

## 4. Update model for cdm

### 4.1 Three install classes, three owners

| Install class | Examples | Who updates | cdm's job |
| --- | --- | --- | --- |
| **System package** | `.deb` via apt, `.rpm` via dnf, `pacman -S cdm`, Flatpak, Snap | The package manager / store | Detect it, show the correct command, never write to `/usr` |
| **Self-managed bundle** | AppImage, portable tarball, `install.sh` prefix, future DMG/MSI | cdm itself | Check, download, verify, atomic apply, rollback |
| **Source checkout** | `git clone` + `cmake --install` | The developer | Report "source build"; `git pull` guidance only |

This distinction is non-negotiable. Automatic self-update on a dpkg-owned
install is how projects break systems and get removed from distros.

### 4.2 What a normal user experiences

**Package-managed user (the majority on Linux):**

```text
$ cdm update check
cdm 0.3.1 is installed by apt (package cdm).
A newer release 0.4.0 is available.
Update with: sudo apt update && sudo apt upgrade cdm
```

The GUI shows a passive banner with the same instruction; it never tries to
replace the binary. If the distro repository is configured, the OS updater does
the work with no cdm interaction at all.

**Self-managed user:**

- Default (`update.mode = "notify"`): check once a day in the background, show a
  notification/banner, open release notes, let the user click **Install**.
- `update.mode = "download"`: download and verify in the background, then ask
  to restart.
- `update.mode = "auto"`: download, verify, apply on next launch (opt-in).
- `update.mode = "off"`: no network access for updates.

**First-run / offline:** no check, no error dialog. A failed check is logged at
debug level and retried on the next interval with jitter.

### 4.3 Trust and privacy

- HTTPS only; the manifest URL is fixed or explicitly overridden by the user.
- **Signed manifest** (minisign or cosign key embedded in the binary) and
  **SHA-256 per asset**. The client verifies both before executing anything.
- **No downgrade** unless the user pins a version; enforce `min_supported` so a
  compromised or stale feed cannot push an ancient vulnerable build.
- **No telemetry.** The check is a conditional GET of a public file. Send only
  `cdm/<version> (<os>; <arch>; <channel>)` as the user agent. No installation
  ID, no account, no query string. Document this in the privacy section.
- **Staged rollout** via a deterministic hash of a random install-local salt and
  the manifest's `rollout` percentage; no server-side user tracking.
- **Verification before execution.** Never run a downloaded installer; apply a
  known archive layout with an allowlist of paths.

### 4.4 Component ownership

| Component | Updated by |
| --- | --- |
| `cdm` daemon, CLI, native host | The same package/bundle as the core |
| `cdm-gui` | Same package on Linux; same bundle on macOS/Windows |
| Browser extensions | The browser's extension store or manual reload; **not** the cdm updater |
| Config/DB | Migrations in the new binary; never overwritten by an update |
| Autostart entries | Package scripts / installer; preserved on upgrade |

The browser extensions need their own version line. Chromium/Firefox require
1–4 numeric components, so encode the RC as the fourth component
(`0.3.1.1`, stable `0.3.1.0`) and document that the extension version is derived
from the product version. Do not reuse the bare base version for two RCs.

---

## 5. Target architecture

### 5.1 Build-time version service

Create `scripts/version.py` with one parser and several emitters:

```text
version.py show                 # human-readable resolved values
version.py check                # fail on any mismatch
version.py emit-c   PATH        # cdm_version.h
version.py emit-rust PATH       # cdm_version.rs (or build.rs env)
version.py emit-json PATH       # build metadata for CI/SBOM
```

Generated C header (in the build tree, not checked in):

```c
#define CDM_VERSION         "0.3.1-rc1"   /* SemVer, for display and comparison */
#define CDM_VERSION_BASE    "0.3.1"
#define CDM_CHANNEL         "rc"
#define CDM_RC              1
#define CDM_PACKAGE_VERSION "0.3.1~rc1"   /* Debian/RPM ordering */
#define CDM_ARCH_VERSION    "0.3.1rc1"    /* pacman */
#define CDM_BUILD_COMMIT    "abc1234"
#define CDM_BUILD_DATE      "2026-12-03T12:00:00Z"
```

Rules:

- `CDM_VERSION` is **always SemVer** (`-rc1`), never `~rc1`.
- Package encodings are generated fields, not runtime strings.
- `CMakeLists.txt` calls `version.py emit-c`; `cdm-gui/build.rs` calls
  `version.py show`; `cdm-release`, the workflow, and the sync script call the
  same module.
- `cdm-gui/Cargo.toml` is updated by the bump script (and `Cargo.lock` is
  refreshed) or the crate keeps a placeholder and only the generated string is
  authoritative. Prefer updating both so Cargo metadata is correct.
- `cdm --version`, `cdm-gui --version`, and `cdm doctor` print
  `cdm 0.3.1-rc1 (abc1234, 2026-12-03, rc)`.
- `scripts/version.py check` replaces the ad-hoc checks in
  `tests/test_release_bump.py` and covers every file in the table in §1.2.

### 5.2 Update manifest

Static JSON, one file per channel/OS/arch (generated by
`scripts/gen-update-manifest.py`):

```json
{
  "schema": 1,
  "channel": "stable",
  "version": "0.4.0",
  "tag": "v0.4.0",
  "released_at": "2026-12-03T12:00:00Z",
  "min_supported": "0.2.0",
  "rollout": 100,
  "kill_switch": false,
  "notes_url": "https://github.com/opu-hossain/cdm/releases/tag/v0.4.0",
  "assets": [
    {
      "os": "linux",
      "arch": "x86_64",
      "format": "appimage",
      "url": "https://.../cdm-0.4.0-linux-x86_64.AppImage",
      "size": 12345678,
      "sha256": "...",
      "signature": "..."        // minisign/cosign over the asset digest
    }
  ]
}
```

Published at a stable path, for example:

```text
https://github.com/opu-hossain/cdm/releases/latest/download/update-stable.json
https://github.com/opu-hossain/cdm/releases/download/v0.4.0/update-stable.json
```

GitHub Releases static files are enough; no server is required. A CDN or
`updates.cdm.example` can be added later without changing the client.

### 5.3 Runtime module layout

```text
src/update/
  version.c/.h        SemVer parse/compare; prerelease ordering; no I/O
  manifest.c/.h       cJSON parse, validate schema/fields, reject unknown future schema
  checker.c/.h        libcurl conditional GET, timeouts, size cap, ETag cache
  policy.c/.h         interval, jitter, channel, rollout, skip/pin decisions
  state.c/.h          atomic JSON state in the state dir (0600)
  apply.c/.h          verify, stage, swap, rollback (calls platform adapter)
  helper.c            tiny detached `cdm-update` helper for replacing a running binary

src/platform/
  install_source.c/.h detect deb/rpm/pacman/flatpak/snap/appimage/portable/
                      source plus msi/winget/pkg/brew/app-bundle
  update_posix.c      versioned directory + symlink swap; AppImage replace+re-exec
  update_windows.c    versioned directory + directory link; MoveFileEx helper
  update_macos.c      .app bundle swap + rollback (POSIX adapter supplies the
                      versioned tree)
```

`version.c`, `manifest.c`, and `policy.c` are pure and unit-tested without a
network or filesystem. `install_source.c` and `apply.c` are the only
platform-sensitive parts, behind headers, matching the existing
`src/platform/*` pattern.

### 5.4 IPC and UI

The daemon owns the network policy and state; clients never fetch the manifest
themselves. Add new message types (never append fields to existing structs):

```text
MSG_UPDATE_STATUS_V1    = 72   // JSON status (current, latest, channel, state)
MSG_UPDATE_CHECK_V1     = 73   // force a check; JSON reply
MSG_UPDATE_DOWNLOAD_V1  = 74   // download+verify; progress events
MSG_UPDATE_APPLY_V1     = 75   // apply+restart (self-managed only)
MSG_UPDATE_AVAILABLE_V1 = 76   // event to subscribers
```

Bump `IPC_PROTOCOL_VERSION` and update `docs/ipc.md` in the same change. Clients
that negotiate an older protocol simply do not see the feature.

CLI surface:

```text
cdm update status
cdm update check [--force]
cdm update download
cdm update apply
cdm update rollback
cdm update channel stable|rc
cdm update on|off
```

GUI surface: a dismissible banner ("cdm 0.4.0 is available — Release notes /
Install"), a Settings → Updates section (channel, mode, last check), and a
restart prompt. Keep the views declarative; all state comes from IPC.

### 5.5 Install-source detection

Do not guess from paths. Install a marker at package time:

- DEB: `/usr/share/cdm/install-source` = `deb`
- RPM: `/usr/share/cdm/install-source` = `rpm`
- Arch: `/usr/share/cdm/install-source` = `pacman`
- Flatpak/Snap: environment (`/.flatpak-info`, `$SNAP`)
- AppImage: `$APPIMAGE`
- Portable: `cdm.portable` marker beside the executable (already supported for
  paths)
- Windows MSI/winget: `%LOCALAPPDATA%\cdm\install-source` = `msi` or `winget`
  (`%ProgramData%\cdm\install-source` also works for a machine-wide install)
- macOS pkg/cask: `/Library/Application Support/cdm/install-source` = `pkg` or
  `brew`
- macOS `.app`: detected from `Contents/MacOS` in the executable path, reported
  as `app-bundle`
- Otherwise: `source` (Windows reports `unknown` rather than guessing)

`cdm update apply` refuses for `deb`/`rpm`/`pacman`/`flatpak`/`snap`/`msi`/
`winget`/`pkg`/`brew` and prints the exact command. This is a one-line,
auditable policy instead of a pile of heuristics.

### 5.6 Configuration

Add generated fields to `config/schema.toml` (and regenerate C, Rust, docs, and
fixtures):

| Key | Type | Default | Range | Apply |
| --- | --- | --- | --- | --- |
| `update.mode` | string | `notify` | `notify`, `download`, `auto`, `off` | hot |
| `update.channel` | string | `stable` | `stable`, `rc` | hot |
| `update.check_interval_hours` | integer | 24 | 1..168 | hot |
| `update.base_url` | string | (empty = built-in) | up to 511 chars | restart |
| `update.pinned_version` | string | (empty) | SemVer or empty | hot |

`update.mode = "off"` and the existing `CDM_OFFLINE`/no-network paths must be
honored. Bump `config_version` and handle migration.

### 5.7 Signing and supply chain

- Sign Git tags with the maintainer key (GPG or SSH signature). The release
  workflow runs `scripts/verify-release-tag.py`; stable tags must verify and RC
  tags may be annotated but unsigned. The rotation/revocation runbook is
  `docs/key-rotation.md`.
- Sign the update manifest and each asset digest with **minisign** (simple,
  single public key, easy to embed) or cosign (already partly wired). Embed the
  public key in the binary and document key rotation. The Phase 4 verifier
  accepts a base64 Ed25519 signature over the SHA-256 digest and embeds the key
  with `-DDOWNLOADMGR_UPDATE_PUBLIC_KEY_HEX=<64 hex chars>`; an unsigned asset
  is accepted only when the manifest omits `signature`.
  `scripts/sign-update-manifest.py` signs every asset digest in a manifest with
  an Ed25519 PEM key; the release workflow runs it when `UPDATE_SIGNING_KEY` is
  configured and passes `UPDATE_SIGNING_KEY_PASSPHRASE` through
  `CDM_UPDATE_KEY_PASSPHRASE`. Configure the matching public key with
  `-DDOWNLOADMGR_UPDATE_PUBLIC_KEY_HEX` in release builds.
- Keep `SHA256SUMS.txt` for manual verification; it also covers the update
  manifests and SBOM.
- `scripts/gen-sbom.py` writes a deterministic CycloneDX SBOM, and the publish
  job creates GitHub build provenance for the assembled assets. Reproducible
  builds use `-DDOWNLOADMGR_REPRODUCIBLE_BUILD=ON` with `SOURCE_DATE_EPOCH`;
  see `docs/reproducible-builds.md`.
- Signing is required for a stable release and optional for an explicitly
  selected RC channel, matching `scripts/verify-release-tag.py` and the release
  workflow guard.

---

## 6. Implementation plan

Each phase is independently shippable and leaves the tree green. The ordering
front-loads the cheap correctness work and defers the risky replacement logic.

### Phase 0 — One version service (1–2 days)

**Files:** `scripts/version.py` (new), `CMakeLists.txt`, `scripts/cdm-release`,
`scripts/sync-release-version.py`, `cdm-gui/build.rs`, `cdm-gui/Cargo.toml`,
`src/main.c`, `src/cli/cli.c`, `browser/*/manifest.json`,
`tests/test_release_bump.py`, `AGENTS.md`.

**Steps:**

1. Implement `version.py` with `show`, `check`, `emit-c`, `emit-rust`,
   `emit-json`. It is the only parser of `.release.toml`.
2. Generate `cdm_version.h` in the build tree; compile it into `cdm`.
   Make `CDM_VERSION` SemVer; expose `CDM_PACKAGE_VERSION` and
   `CDM_ARCH_VERSION` for packaging.
3. Replace the CMake regex, the Bash `read_release`, the inline workflow
   Python, and the Rust line parser with calls to `version.py`.
4. Sync `cdm-gui/Cargo.toml` in the bump script; keep the generated
   `CDM_VERSION` as the displayed value.
5. Encode the extension RC as a fourth numeric component and generate both
   manifests from the product version.
6. Add `cdm --version`/`cdm version` and `cdm-gui --version`.
7. Extend `version.py check` to cover `.release.toml`, CMake, PKGBUILD, Cargo,
   both manifests, README, CONTRIBUTING, notes, and checklist; make it the CI
   gate.

**Acceptance:** `version.py check` passes on the current tree and fails on any
single-field mismatch; `cdm --version` prints `0.3.1-rc1`; no other file parses
`.release.toml`; `ctest` and `cargo test` pass.

### Phase 1 — Changelog and release metadata (1–2 days)

**Files:** `CHANGELOG.md` (new), `docs/RELEASE_NOTES.md`,
`scripts/sync-release-version.py`, `.github/workflows/release.yml`,
`tests/test_release_bump.py`.

**Steps:**

1. Adopt Keep a Changelog. Move the useful "Unreleased" material into it.
2. Stop rewriting historical version strings in docs during a bump; only the
   current release section changes.
3. Generate the GitHub release body. The current workflow uses the commit range between release tags.
4. Add `scripts/gen-update-manifest.py` and generate a manifest skeleton for
   each channel/OS/arch from the release asset directory.

**Acceptance:** a bump adds one changelog section and does not edit older
sections. The release body lists the commits in the release range. The manifest validates
against its JSON schema.

### Phase 2 — Update core + CLI (3–5 days)

**Files:** `src/update/{version,manifest,checker,policy,state}.c/.h`,
`src/platform/install_source.c/.h`, `config/schema.toml`,
`tests/test_update_*.c`, `tests/CMakeLists.txt`, `src/cli/cli.c`,
`src/main.c`, `docs/config.md` (generated).

**Steps:**

1. Implement SemVer parse/compare with prerelease ordering
   (`rc.2 < rc.10 < 1.0.0`) and a table-driven test.
2. Implement manifest parse/validate with size limits and schema rejection.
3. Implement the conditional GET with a 5-second connect timeout, 10-second
   total, 256 KiB cap, HTTPS-only, and same-host redirects.
4. Implement the state file atomically (`0600`, same-directory temp + rename).
5. Implement policy: interval, ±10% jitter, channel, rollout bucket, skip/pin.
6. Add install-source detection with the marker file and environment checks.
7. Add `cdm update status|check` and wire `cdm doctor` to report the source,
   channel, and last check.
8. Add loopback HTTP tests and a fake release directory.

**Acceptance:** `cdm update check` works offline with a clear message, respects
`off`, makes at most one request per interval, rejects a bad signature, and
never writes outside the state/cache directories.

### Phase 3 — Daemon ownership, IPC, GUI, notifications (3–5 days)

**Files:** `src/platform/ipc_protocol.h`, `src/platform/ipc_socket.c`,
`src/daemon/daemon.c`, `src/utils/notify.c`, `docs/ipc.md`,
`cdm-gui/src/ipc/`, `cdm-gui/src/model/`, `cdm-gui/src/ui/`.

**Steps:**

1. Add messages 72–76 as versioned JSON payloads; bump the IPC version; update
   `docs/ipc.md`.
2. Move the periodic check into the daemon with a dedicated low-priority
   thread or timer; never block the scheduler.
3. Emit a notification once per version; persist "notified" in the state file.
4. Add the GUI banner, settings panel, and a `#[gpui::test]` for both.
5. Keep the GUI network-free; all state is IPC.

**Acceptance:** old clients still connect; a new client against an old daemon
degrades cleanly; the GUI test suite passes; the daemon does not check when
`update.mode = "off"`.

### Phase 4 — Verified apply and rollback (3–5 days)

**Status: implemented for self-managed bundles through the CLI.** The layout is
`<root>/versions/<version>/bin/cdm` with `<root>/current` pointing at the active
version and `<root>/.previous` recording the rollback target. Package-managed
installs are refused before any network or filesystem work. The daemon IPC
download/apply messages and the GUI Install action remain follow-up work.

**Files:** `src/update/apply.c`, `src/update/helper.c`, `src/platform/update_*.c`,
`CMakeLists.txt`, packaging scripts, `tests/test_update_apply.py`.

**Steps:**

1. Download to a private staging dir, verify size + SHA-256 + signature,
   extract with an allowlist, and stage a versioned directory.
2. Linux self-managed: atomic `current` symlink swap, keep the previous
   version; AppImage: replace the file and re-exec; portable: sibling tree.
3. Use a detached helper to replace a running binary; the daemon exits, the
   helper swaps and restarts it.
4. Refuse for package-managed installs and print the exact manager command.
5. Add `cdm update rollback` and crash-injection tests (kill between steps).

**Acceptance:** an N-1 install updates to N in a temp prefix; a modified asset
is rejected; a failed swap leaves the old version runnable; rollback restores
N-1; a dpkg-owned install refuses and prints the apt command.

### Phase 5 — Real distribution channels (ongoing)

**Status: implemented in the repository; external publication is credential-gated.**
The release workflow builds and publishes the DEB, RPM, Arch package, portable
tarball, and AppImage, and the manifest generator accounts for every format.
`install.sh` installs the checksum-verified tarball into a versioned
`<root>/versions/<version>` tree with a `current` symlink, so the Phase 4
self-updater can apply and roll back it. `packaging/apt` publishes a signed
static APT repository when `APT_GPG_PRIVATE_KEY` is configured;
`packaging/fedora` provides the COPR spec; `packaging/aur/cdm-bin` is the binary
AUR package; and `packaging/flatpak` carries the sandboxed manifest. The AUR,
COPR, and APT jobs skip cleanly until their secrets are present. Flathub
submission still needs the Rust GUI's cargo dependencies vendored with
`packaging/flatpak/generate-cargo-sources.sh`.

**Files:** `packaging/`, `.github/workflows/release.yml`, `install.sh`,
`packaging/flatpak/`, `packaging/aur/`, repository metadata.

**Steps:**

1. Publish the Arch package and add an AUR `cdm-bin` package.
2. Add an AppImage build (linuxdeploy) so the self-update path has a real
   artifact.
3. Publish a signed apt repository (GitHub Pages + `aptly`/`reprepro`) and a
   Fedora COPR or OBS project.
4. Add a Flatpak manifest for Flathub (the preferred sandboxed desktop path).
5. Add `install.sh` (checksum-verified, version-pinned) for tarball users.
6. Extend the release workflow to publish tarball, AppImage, Arch, and the
   signed manifest, not just `.deb`/`.rpm`.

**Acceptance:** a clean Debian, Fedora, and Arch machine can install and upgrade
through its package manager; Flatpak installs; `install.sh` verifies the
checksum; the manifest lists every published asset.

### Phase 6 — Windows and macOS adapters (after the port)

**Status: platform-neutral groundwork implemented; native runtime gated on the
port.** `cdm_update_manifest_select_asset()` ranks assets by OS, architecture,
and a per-platform format preference, with a `universal` fallback; install
sources now cover `msi`, `winget`, `pkg`, `brew`, and `app-bundle`;
`src/platform/update_windows.c` implements the versioned-directory/link adapter
and helper restart; `src/platform/update_macos.c` implements `.app` bundle
replacement and rollback; `packaging/windows/` carries a per-user MSI definition
and winget manifests; `packaging/macos/` carries bundle/pkg/signing/notarization
scripts; and `scripts/gen-appcast.py` emits a Sparkle-compatible feed from the
same manifest. The C update core still depends on POSIX (archive extraction,
`apply.c`, `state.c`), so Windows/macOS builds, Authenticode/notarization, and
the native install/upgrade/uninstall gates remain unverified until
`docs/platform-port.md` is implemented and run on native runners.

**Files:** `src/update/manifest.c/.h`, `src/update/service.c/.h`,
`src/platform/install_source.c/.h`, `src/platform/update_posix.c`,
`src/platform/update_windows.c`, `src/platform/update_macos.c`,
`src/update/helper.c`, `packaging/windows/`, `packaging/macos/`,
`scripts/gen-appcast.py`, `docs/platform-port.md`.

**Steps:**

1. Implement the same manifest/policy core; add `os`/`arch` asset selection.
2. Windows: per-user installer (MSI/MSIX or Velopack), Authenticode, helper
   replacement, `winget` manifest.
3. macOS: notarized `.app`/DMG, bundle swap + relaunch, optionally a
   Sparkle-compatible appcast generated from the same manifest.
4. Extend the platform-port verification matrix with install/upgrade/uninstall.

**Acceptance:** the platform-port gates for install/upgrade/uninstall pass on
native runners; the update manifest is unchanged on the server side. Until the
port lands, the Linux suite covers asset selection, install-source labels, and
appcast generation, and the packaging definitions are reviewed but not built.

### Phase 7 — Hardening (continuous)

**Status: implemented in the repository; external credentials and native
runners still gate a few verifications.** Signed-tag verification runs in the
release workflow and stable tags must verify; the key-rotation and revocation
runbook is `docs/key-rotation.md`. The release publishes a deterministic
CycloneDX SBOM (`scripts/gen-sbom.py`), GitHub build provenance, checksums, and
optional cosign signatures. Reproducible builds use
`-DDOWNLOADMGR_REPRODUCIBLE_BUILD=ON` with `SOURCE_DATE_EPOCH`, and
`scripts/check-reproducible-build.sh` performs the optional two-pass binary
comparison. The manifest schema now has `kill_switch`; `rollout` and
`kill_switch` are workflow-dispatch inputs, while tagged releases default to a
full rollout. `.github/dependabot.yml` plus `docs/security-response.md` cover
dependency review and incident response. `docs/deprecation-policy.md` defines
the two-minor-line support window, and `scripts/version.py`/the manifest
generator emit `min_supported` from that policy. Deploying these controls still
depends on repository secrets (`RELEASE_GPG_PUBLIC_KEY` or
`RELEASE_ALLOWED_SIGNERS`, `UPDATE_SIGNING_KEY`, and the package-channel
credentials) and on native Windows/macOS runners for their packaging gates.

**Files:** `scripts/verify-release-tag.py`, `scripts/gen-sbom.py`,
`scripts/check-reproducible-build.sh`, `.github/dependabot.yml`,
`.github/workflows/release.yml`, `CMakeLists.txt`, `docs/key-rotation.md`,
`docs/security-response.md`, `docs/deprecation-policy.md`,
`docs/reproducible-builds.md`, `SECURITY.md`, `src/update/`, tests.

**Steps:**

1. Verify annotated tags in CI and require a verifiable signature for stable
   releases; document key rotation and revocation.
2. Publish an SBOM and build provenance with the release; add reproducible
   compiler flags and a two-pass check.
3. Add a manifest `kill_switch` alongside the rollout percentage and wire both
   to the release workflow.
4. Enable grouped Dependabot updates for Actions and Cargo, and publish a
   security-response policy.
5. Encode the two-minor-line support window as `min_supported` and document
   IPC/DB/config compatibility.

**Acceptance:** `version.py check`, the C/Python/Rust suites, and
`tests/test_hardening.py` pass; a stable tag without a verifiable signature is
rejected; the release publishes an SBOM/provenance and checksum-verified
manifest; a `kill_switch` manifest stops every client from applying that
release; `min_supported` follows the documented two-line policy. The optional
two-pass reproducibility check is documented rather than run on every CI job
because it compiles the tree twice. Native install/upgrade/uninstall gates
remain tied to the platform port.

---

## 7. Test plan

| Layer | Tests |
| --- | --- |
| Version service | `version.py check` on a clean tree; mutate each field and expect failure; golden encodings for `rc`, `stable`, `0.0.1`, multi-digit RC |
| SemVer | `1.0.0-rc.2 < 1.0.0-rc.10`, `1.0.0-rc.1 < 1.0.0`, build metadata ignored, invalid input rejected |
| Manifest | valid parse; unknown schema rejected; missing/invalid asset fields rejected; oversized response rejected; OS/arch/format selection and `universal` fallback |
| Checker | loopback 200/304/404/500/timeout; ETag cache; redirect same-host allowed, cross-host rejected; `off` makes no request |
| Policy | interval and jitter bounds; rollout bucket deterministic; pinned version; `min_supported` blocks old versions |
| Install source | marker file for each package, including `msi`/`winget`/`pkg`/`brew`/`app-bundle`; `$APPIMAGE`; `cdm.portable`; bundle `Resources` marker; Flatpak/Snap env; source/unknown fallback |
| Apply | checksum mismatch; bad signature; downgrade; crash between stages; rollback; package-managed refusal |
| IPC | old client/new daemon and new client/old daemon; event delivery; JSON size limits |
| GUI | `#[gpui::test]` for banner visibility, settings persistence, and "install" action routing |
| Packaging | install/upgrade/uninstall on Debian, Fedora, Arch, Flatpak; file ownership unchanged after self-update refusal; Windows MSI/winget and macOS pkg/app-bundle definitions await native runners |
| Appcast | generated from a manifest; only macOS zip/dmg items; numeric build ordering; `--check` rejects missing items and insecure enclosures |
| Release signing | signed/unsigned/lightweight/missing tags; `--require-signed` rejects an unsigned stable tag; SSH and GPG verification share `git verify-tag` |
| Hardening | Dependabot ecosystems; security/deprecation/key-rotation docs; SBOM determinism and hash validation; manifest `kill_switch`; computed `min_supported` |
| End-to-end | publish a fake release to a local static server; update from N-1 to N in a temp prefix |

All network tests use loopback, consistent with the existing suite. No test
requires GitHub or a real update server.

---

## 8. Migration and rollback

- **Compatibility:** `min_supported` prevents too-old clients from jumping
  forward; the daemon and CLI negotiate IPC as they do today.
- **State:** the update state file is additive. A missing file means "never
  checked". A corrupt file is ignored and rewritten.
- **Config:** new `update.*` keys default to safe values; a missing key uses the
  default; `config_version` is bumped only if the on-disk shape changes.
- **Binary rollback:** keep the previous versioned directory for at least one
  release. `cdm update rollback` swaps back and restarts.
- **Release rollback:** if a release is bad, publish a new patch and set
  `min_supported` forward. Never delete old assets that clients may still be
  downloading.
- **Package-manager rollback:** out of scope; document the distro's downgrade
  command.

---

## 9. Decisions needed

1. **Signing tool:** minisign (simplest, one key, easy to embed) vs cosign
   (already partially wired, transparency log). Recommendation: minisign for
   the manifest and asset digests, cosign optional for the GitHub release.
2. **Self-update artifact:** AppImage vs portable tarball vs both. Recommendation:
   both; AppImage is the best normal-user story, the tarball covers servers.
3. **Update host:** GitHub Releases static files vs a dedicated domain.
   Recommendation: start with GitHub, keep `update.base_url` configurable.
4. **RC channel default:** should RC users auto-follow RC releases? Recommendation:
   `update.channel` defaults to the channel of the running build, but the user
   can switch.
5. **Windows packaging:** per-user WiX MSI plus winget is the Phase 6
   definition, with a versioned zip for self-update; MSIX or Velopack remain
   future options. The manifest schema stays neutral. `packaging/windows` is
   unbuilt until the port lands.
6. **Extension distribution:** Chrome Web Store/Firefox AMO vs manual unpacked.
   The in-app updater should not manage extensions; document the store path.
7. **Support window:** last two minor lines vs N-1. Recommendation: two minor
   lines for security fixes, one for features.

---

## 10. Non-goals

- Replacing the package manager's ownership of `/usr`.
- Silent self-update on package-managed installs.
- A custom update server or account system.
- Telemetry, install IDs, or per-user rollout tracking.
- Updating browser extensions from the daemon.
- Delta updates in the first version (add later if bandwidth justifies it).
- Porting Windows/macOS as part of this work; the adapters are designed now and
  implemented with the platform port.

---

## 11. Summary of concrete changes

| Change | Why |
| --- | --- |
| `scripts/version.py` as the only parser | Eliminates five-way drift |
| `CDM_VERSION` is SemVer; package forms are generated | Correct runtime reporting and ecosystem ordering |
| Sync `cdm-gui` Cargo version | SBOM/crash metadata matches the product |
| Extension version gets a numeric RC component | Two RCs are distinguishable |
| Changelog replaces bump-rewritten notes | History is immutable |
| Signed `update-<channel>.json` + per-asset SHA-256/signature | Verifiable, static-hosted updates |
| `src/update/` pure core + platform adapters | Cross-platform without duplicating logic |
| OS/arch/format asset selection | The same manifest serves AppImage, tarball, zip, MSI, and DMG hosts |
| Install-source marker and refusal policy | Never fight the package manager or app store |
| Windows MSI/winget + macOS app/pkg definitions | Native channels are ready when the port lands |
| Sparkle appcast from the update manifest | One release feed, two consumers |
| Distro repos, AUR, Flatpak, AppImage, `install.sh` | Normal users update through their platform |
| `cdm update ...`, GUI banner, notifications | Low-friction, opt-in update UX |
| Staged rollout and `min_supported` | Safe, reversible releases |
| Signed-tag verification and key rotation | The release identity is cryptographically checked and recoverable |
| SBOM, provenance, reproducible flags | Users and packagers can verify what was built and how |
| Manifest `kill_switch` | A bad release can be paused without deleting assets |
| Dependabot + security-response policy | Dependency and incident work has an owner and a timeline |
| Two-minor-line deprecation policy | Support promises are explicit and machine-readable |
