# Security policy

## Supported versions

cdm supports the current minor line and the one immediately before it. Fixes
land on the current line first and are backported when the older line is still
within its support window. The update feed publishes the same boundary as
`min_supported`; clients older than that value are told to install manually.

| Version line | Security fixes | Feature fixes |
| --- | --- | --- |
| `0.3.x` (current) | Yes | Yes |
| `0.2.x` (previous) | Yes | No |
| `0.1.x` and older | No | No |

The table tracks the current checkout; `python3 scripts/version.py get
min_supported` is the authoritative value for a release and the generated
update manifest is authoritative once published. The full deprecation rules
are in [docs/deprecation-policy.md](docs/deprecation-policy.md).

## Report a vulnerability

Please email **opuhossain@tutamail.com** privately with a description of the
issue, reproduction steps, affected version or commit, and potential impact.
This is the public maintainer address listed in `packaging/arch/PKGBUILD`. Do
not put exploit details in a public issue before maintainers have had a chance
to assess the report.

If the repository's GitHub Security page offers **Report a vulnerability**, you
may use that private reporting form instead. Its availability depends on a
repository setting; this policy does not assume it is enabled.

## Response process

Maintainers aim to:

1. Acknowledge a report within **3 business days**.
2. Complete an initial severity assessment within **10 business days**.
3. Ship a fix for critical or high-severity issues within **30 days**, and for
   other issues in the next scheduled patch release.
4. Coordinate public disclosure with the reporter, normally within **90 days**
   of the acknowledgement. A shorter embargo is used when exploitation is
   active; a longer one only by agreement with the reporter.

A report that is not a security issue is redirected to the normal issue tracker
without public details. A report about a third-party dependency is handled with
Dependabot and the upstream project, with an advisory when cdm users must act.

The detailed triage, embargo, advisory, and release steps are in
[docs/security-response.md](docs/security-response.md). Signing-key and release
tag procedures are in [docs/key-rotation.md](docs/key-rotation.md).

## Scope

The current source and package configuration target Linux. Windows and macOS are
not yet supported. Include the exact cdm version, operating system, and package
or build method in a report when relevant.

In scope includes the daemon, CLI, browser popup, native messaging host, Rust
desktop client, update checker/download/apply path, packaging scripts, and the
release workflow. Reports that require a compromised maintainer account, a
malicious local administrator, or physical access to an unlocked machine are
generally out of scope.
