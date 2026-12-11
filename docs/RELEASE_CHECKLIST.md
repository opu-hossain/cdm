# Release checklist: 0.4.1-rc2 draft

This checklist is for the current Linux release candidate. A checked item must reflect a completed verification run; package configuration alone is not release validation.
After `scripts/cdm-release bump` changes the version, all checkboxes reset. Dated observations then describe earlier candidates until the checks are repeated.

## GitHub Actions

Pull requests to `main` and `dev` run the single `Verify` check. Run **Distribution packages** manually to build Fedora, Arch, or both before merging packaging changes. Tagged releases use the same distro build jobs and run the optimized C and browser tests before producing the Ubuntu packages.

When rolling out this workflow, let `Verify` pass on the migration PR. In the `main` ruleset, replace the five legacy required status checks with `Verify` from GitHub Actions before merging that PR.

Preview the GitHub release notes with `python3 -B scripts/release-commits.py <tag>` from a full checkout. Confirm the commit range starts after the previous release tag, including RC tags, and ends at the new tag.

To publish, push the matching annotated tag or dispatch **Release** from that tag or its exact commit on `main`. Stable tags require a verified signature. Manual version and channel inputs assert the values from `.release.toml`. Set rollout or withdrawal when dispatching the active tag for a channel.

## Scope

- [x] Confirm the release version in `.release.toml`, CMake, and the PKGBUILD agrees (2026-12-12).
- [ ] Confirm the README and release notes describe shipped Linux features and mark Windows/macOS as unsupported (2026-12-03 source review).
- [ ] Confirm browser integration is described as manual unpacked/temporary extension installation with per-user native-host registration (2026-12-03 source review).

## Build and runtime checks

- [x] Configure and build the Release core tree with `BUILD_TESTING=ON` (74/74 CTest targets, 2026-12-12, local Arch host).
- [x] Run the full Debug CTest suite (74/74, 2026-12-12). The Rust client passed formatting, Clippy, and `cargo test --locked --offline` (209 passed, 2 ignored).
- [ ] Repeat the sanitizer checks. On 2026-12-03, 24 Criterion targets aborted before assertions in this environment, also reproduced outside cdm.
- [ ] Run `cdm daemon status`, `disable`, and `enable` in an isolated user environment; verify the output and exit codes in [daemon startup](daemon-autostart.md).
- [ ] Start `cdm daemon` twice and verify one serving PID; restart after `SIGKILL` to check stale socket recovery.
- [ ] Upgrade a direct CMake install while its daemon is running. Confirm it exits before replacement and that the next launch uses the new binary.
- [ ] Verify the installed Rust GUI (`cdm-gui`), `cdm cli` commands, and native browser host from a clean prefix. The Rust GUI unit/interaction suite passes headlessly and `cdm-gui` builds in the Fedora and Ubuntu package containers; visual interaction is still unchecked.
- [ ] On a release desktop, inspect queue schedules/actions, category editing, tray controls, clipboard review, and both GUI themes. Confirm dialogs before destructive actions.
- [ ] In installed Chromium and Firefox, load each extension and register its native host. Verify confirmation/progress, context consent, filters/exclusions, context menus, and URL refresh against a local HTTP server.
- [ ] Download ffmpeg-generated HLS and DASH VOD over `127.0.0.1` and verify both published outputs contain playable video and audio with ffprobe (2026-09-28).
- [ ] Confirm direct video/HLS/DASH offers through the in-frame picker in both installed browsers; verify missing-ffmpeg behavior and that unsupported YouTube site streams are not offered.
- [ ] Confirm staged `/etc/xdg/autostart/cdm-daemon.desktop`, desktop launcher, browser extension files, `cdm-gui` (DEB/RPM), and native-host binary are present (`DESTDIR` install and DEB/RPM file-list inspection, 2026-12-03).

## Package checks

- [ ] Build a DEB and inspect/install it on Debian or Ubuntu. A Ubuntu 24.04 container dry run built the DEB with `cdm-gui` and ran 51/51 CTest targets (2026-12-03); installation and runtime checks remain pending. Arch-host CPack generation and file-list inspection also pass.
- [x] Build an RPM and inspect/install it on Fedora 45 x86_64 (2026-12-12). A fresh container resolved the required dependencies, installed the package, and reported matching CLI and GUI versions. The package includes the native host, browser bundles, and autostart entry.
- [ ] Build the Arch package with `./scripts/cdm-release arch` on Arch and inspect/install it with `pacman -U`. The in-repo PKGBUILD builds the C core and `cdm-gui`; the published Arch asset is also consumed by the `cdm-bin` AUR package.
- [ ] Verify local CPack package names and versions against `.release.toml`: `cdm-0.4.1-rc2-Linux.deb` / `.rpm`, internal version `0.4.1~rc2`. Release workflows copy them to architecture-specific names; those published artifacts remain unchecked.
- [ ] Verify the Arch PKGBUILD source checksum before publication; it currently uses `sha256sums=('SKIP')`.
- [ ] Check each package's dependencies, file list, autostart entry, and remove/upgrade behavior.

## Distribution channels

- [ ] Build the portable tarball with `packaging/tarball/build-bundle.sh` and install it with `install.sh` into a clean prefix; verify the SHA-256 check rejects a modified archive and that `cdm update apply`/`rollback` work on the versioned layout.
- [ ] Build the AppImage with `packaging/appimage/build.sh` on a clean host; run it, then verify `cdm update apply` replaces it and keeps a `.previous` copy.
- [ ] Publish the Arch package and `cdm-bin` to AUR; install it on a clean Arch machine and confirm `pacman -Syu` upgrades it.
- [ ] Publish the signed APT repository to `gh-pages`; on a clean Debian/Ubuntu machine add the key and source, then install and upgrade with `apt`.
- [ ] Build the Fedora COPR spec (`packaging/fedora/cdm.spec`) and install/upgrade from COPR on a clean Fedora machine.
- [ ] Build the Flatpak from `packaging/flatpak/` and run it; for Flathub, replace the network build with vendored cargo sources first.
- [ ] Confirm `update-<channel>.json` lists every published asset (DEB, RPM, Arch, AppImage, tarball) with matching SHA-256 values.
- [ ] Confirm `SHA256SUMS.txt`, `install.sh`, and the update manifests are attached to the matching release.
- [ ] Check `releases/latest/download/update-stable.json` and `update-rc.json` for each channel already published. Check that their asset URLs point to the matching version tags. On an existing RC install, select the RC channel before checking for its update notification.
- [ ] On a native Windows runner, build the MSI with `packaging/windows/build-msi.ps1`, sign it with Authenticode, validate the winget manifests with `winget validate`, and verify install/upgrade/uninstall plus the `msi`/`winget` install-source marker.
- [ ] On a native macOS runner, build the app bundle and pkg with `packaging/macos/`, sign and notarize both, verify the `app-bundle`/`pkg` markers and bundle rollback, and generate `appcast.xml` with `scripts/gen-appcast.py`.

## Release hardening (Phase 7)

- [ ] Confirm the release tag is annotated and, for a stable release, signed by a key in `docs/key-rotation.md`; run `python3 scripts/verify-release-tag.py <tag> --require-signed`.
- [ ] Generate `cdm-sbom.cdx.json` with `scripts/gen-sbom.py` and confirm it lists every published asset with a matching SHA-256.
- [ ] Confirm GitHub provenance was created for the release assets and `gh attestation verify <file> --repo opu-hossain/cdm` succeeds.
- [x] Run `scripts/check-reproducible-build.sh` with a fixed `SOURCE_DATE_EPOCH` (matching `cdm` and `cdm_native_host` binaries, 2026-12-12).
- [ ] Confirm the manifest `min_supported` follows `docs/deprecation-policy.md`, and set `rollout`/`kill_switch` deliberately for the release.
- [ ] Review open Dependabot pull requests and confirm no unpatched security advisory affects the release.

## Publish only after acceptance

- [ ] Create the matching `v0.4.1-rc2` tag from the intended commit and verify its signature.
- [ ] Generate `SHA256SUMS.txt` from the exact files to upload, then run `sha256sum -c SHA256SUMS.txt` in that directory.
- [ ] Upload artifacts, checksums, SBOM, provenance, and release notes to the matching release.
- [ ] Check each public download URL and installation command on a clean target.

See [browser integration](browser-integration.md) and [daemon startup](daemon-autostart.md) for setup and behavior. Do not use `cdm --help` or `cdm cli --help` as a release check: those are not supported help modes in the current CLI.
