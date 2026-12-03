# Security response and dependency policy

This runbook implements the security-response side of Phase 7. The public
promise and supported versions are in [SECURITY.md](../SECURITY.md).

## Intake

1. Reports arrive through the private address in `SECURITY.md` or the GitHub
   private vulnerability form when the repository enables it. Never move a
   report into a public issue before disclosure.
2. Record the reporter, affected versions/commits, platform, install source,
   reproduction steps, and requested credit in a private GitHub Security
   Advisory draft. Use the draft as the single shared record.
3. Acknowledge within 3 business days. If the report is not security-relevant,
   say so and point at the normal issue tracker without copying details.

## Triage and severity

Use CVSS 3.1 as a guide, with cdm-specific judgment:

| Severity | Examples | Target |
| --- | --- | --- |
| Critical | Remote code execution in the daemon/native host, update signature bypass | Fix and release within 7 days |
| High | Local privilege boundary escape, path traversal that writes outside the download root, credential disclosure | 30 days |
| Medium | Denial of service against the daemon, TLS/redirect policy weakening, sensitive log output | Next patch release |
| Low | Hardening gaps with a realistic pre-condition | Next minor release |

Temporarily reduce exposure with an update-manifest `kill_switch` for the
affected release when the updater itself is involved. Do not delete old
release assets: clients may be mid-download, and the manifest is the control
plane.

## Fix and verification

1. Develop on a private branch or fork. Add a regression test that fails
   before the fix and passes after it.
2. Run the full C, Rust, and Python suites. For update or packaging changes also
   run the relevant loopback update tests.
3. Prepare the advisory, affected/fixed versions, and upgrade instructions.
4. For a release, follow [RELEASE_CHECKLIST.md](RELEASE_CHECKLIST.md) and the
   tag-signing steps in [key-rotation.md](key-rotation.md).
5. If the vulnerability is in a vendored library, update `src/vendor/` and the
   license/notice files in the same change. If it is a Cargo dependency, use
   the Dependabot pull request or a focused bump with `cargo update -p`.

## Disclosure

- Publish a GitHub Security Advisory, request a CVE when the issue affects
  downstream packagers, and credit the reporter if requested.
- Publish the fixed release before or together with the advisory. Point the
  advisory at the release tag and the fixed version.
- Set `min_supported` forward only when older clients must stop using the
  affected updater path; otherwise keep the normal two-minor-line window.
- Announce through the release notes and, when appropriate, the package
  channels (AUR, COPR, APT repository).

## Dependency automation

`.github/dependabot.yml` opens grouped weekly pull requests for GitHub Actions
and the `cdm-gui` Cargo workspace. Review dependency PRs like code:

1. Check the upstream changelog and any security advisory.
2. Run `cargo fmt --check`, `cargo clippy --all-targets --locked`, and
   `cargo test --locked` inside `cdm-gui/`.
3. Run the C suite when a dependency can affect the daemon or shared tooling.
4. Merge only after CI is green. Security fixes may be merged outside the
   weekly cadence.

Vendored C sources (`src/vendor/`, the pinned curl fallback) do not have a
package manager and are updated manually with a focused review.

## After an incident

Record the timeline, root cause, detection gap, and follow-up work in the
advisory or a private post-mortem. If a signing key is involved, follow
[key-rotation.md](key-rotation.md) before publishing another release.
