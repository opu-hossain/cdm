# Settings and configuration architecture

Status: Phase 1 implemented, 2026-12-03. Phase 2 implemented, 2026-12-03.
Phase 3 implemented, 2026-12-03. Phase 4 implemented, 2026-12-03. Sections
1–2 describe the state before that work; the Phase 1–4 notes in §13 record what
changed. This document supersedes no other; it relates to
`docs/ipc.md`, `docs/platform-port.md`, and `docs/RELEASE_CHECKLIST.md`.

This document answers two questions:

1. Should settings stay in TOML, move into SQLite, or move into the app bundle?
2. What needs to change so settings are correct, cross-platform, and invisible
   to normal users?

The short answer: **keep TOML, but demote it from "the settings database" to
"the user override layer". The daemon becomes the only writer, clients use a
typed IPC API, paths come from a platform module, and secrets leave the file.**
Do not put mutable settings inside the application bundle, and do not move
global preferences into SQLite.

---

## 1. What exists today

| Layer | Implementation | Location |
| --- | --- | --- |
| File format | TOML | `$HOME/.local/share/cdm/config.toml` on every OS |
| Loader | C, vendored `tomlc17` | `src/utils/config.c` (`config_init`) |
| Writer | C, hand-written `fprintf` | `src/utils/config.c` (`config_save`) |
| In-memory state | Process globals | `g_max_concurrent`, `g_default_dir`, ... |
| Apply signal | IPC `MSG_RELOAD_CONFIG` | `src/platform/ipc_socket.c` |
| GUI read/write | Rust parses and writes the file directly | `cdm-gui/src/config.rs` |
| Export/import | C reads/writes settings inside the JSON bundle | `src/persistence/export.c` |

The Rust GUI uses the file directly; the CLI goes through the daemon. The GUI
writes TOML itself, then asks the daemon to reload. The daemon also rewrites
the file during a replace-import.

## 2. Problems found in the current implementation

These are not hypothetical; each one is visible in the current source.

1. **The path is not cross-platform.** `get_config_path()` and the daemon's
   `get_data_dir()` hardcode `$HOME/.local/share/cdm`. The Windows branch uses
   `%USERPROFILE%` but still appends `.local/share`. macOS has no branch. The
   header comment already claims platform-specific locations that the code does
   not implement.
2. **There are two writers.** The Rust GUI writes `config.toml` directly; the C
   GUI/import path calls `config_save()`. A save from one can silently discard
   changes made by the other.
3. **The C writer is lossy.** `config_save()` rewrites a fixed list of sections
   with `fprintf`. Unknown keys, comments, and sections it does not know (for
   example the legacy `[sites]` section still accepted by `export.c`) are
   destroyed. The Rust writer does the opposite and preserves unknown keys, so
   the two writers produce different files.
4. **Parse errors are silent.** A single TOML syntax error makes `config_init()`
   discard the entire file and run on defaults, with only a log line. The user
   sees settings "revert" with no explanation.
5. **Clients read the file instead of asking the owner.** If the GUI and daemon
   disagree about `HOME`, `XDG_CONFIG_HOME`, a Flatpak sandbox, or a systemd
   user unit environment, the GUI edits a file the daemon never reads.
6. **Secrets are plaintext.** Proxy password and scanner arguments are stored in
   TOML, copied into process memory, and included in exports when
   `--include-secrets` is used. File permissions depend on the process umask;
   there is no explicit `0600` guarantee.
7. **Reload is not atomic.** `config_init()` resets globals first, then fills
   them in; `config_get()` copies only the network subset under a mutex. A
   worker or scheduler thread can observe a mix of old and new values while a
   reload is in progress. `config_get_default_download_dir()` also hands out a
   pointer into a buffer that a reload can rewrite.
8. **The schema is duplicated.** C defaults/ranges and Rust defaults/ranges are
   maintained by hand in two languages. This has already caused behavioral drift
   (for example URL-to-filename derivation). Every new setting must be added in
   at least four places: C struct, C loader, C writer, Rust loader/writer/UI.
9. **Dead settings are exposed or loaded.** Rust loads `[ui] theme` but always
   renders the dark palette. The settings UI currently hides theme and locale
   because they are not implemented. Loading settings that have no effect is
   worse than not loading them.
10. **No CLI config surface.** There is no `cdm config get/set/list/check/path`,
    so scripting and headless setup require hand-editing TOML.
11. **No config version or migration.** Unlike the SQLite schema
    (`PRAGMA user_version`), the TOML file has no version marker. Renaming or
    changing a key is a silent break.
12. **Protocol documentation has drifted.** `docs/ipc.md` says protocol v13;
    `IPC_PROTOCOL_VERSION` is 17. New settings messages must not repeat that
    pattern.

## 3. Decision

### Keep TOML as the on-disk format

TOML is the right format for this application:

- It is text, diffable, copyable between machines, and editable by power users.
- The CLI and the daemon can read it before any database is open.
- It survives a corrupted database and is easy to back up.
- It costs no schema migration machinery for roughly two dozen scalar fields.
- It works identically on Linux, macOS, and Windows without a second
  implementation per OS.

### But make the daemon the only writer

The daemon already owns the queue, database, workers, and IPC socket. It should
also own the settings snapshot and the file. The GUI, CLI, and browser host
become clients of a small, typed settings API. This removes split-brain writes,
makes live apply deterministic, and lets the GUI work in a sandbox where it
cannot see the daemon's config path.

### Treat the file as an override layer, not as the bundle

Ship compiled defaults. On first run, no file is required. The file appears only
when a user changes something (or runs `cdm config init`). Never write settings
inside the `.app`, AppImage, Flatpak, Debian package, or install directory:
those are read-only, shared, and often replaced on update.

For a portable build, add an explicit portable mode (`cdm.portable` marker next
to the executable, or `CDM_CONFIG_HOME`) that keeps config and data in a sibling
directory. This is a feature, not the default.

### Do not move global preferences into SQLite

SQLite is the right home for downloads, chunks, queues, and categories: many
rows, transactional updates, foreign keys, and crash recovery. Global
preferences are twenty-odd values that a human may want to inspect or copy.
Putting them in SQLite would:

- add a second migration surface;
- make `config.toml`-style dotfile management impossible;
- require the daemon (or a second DB opener) for every CLI config command;
- make "reset config" a SQL operation instead of deleting a file;
- couple daemon startup settings (timeouts, concurrency) to DB health.

If a future feature becomes per-queue or per-category (for example per-queue
speed limits or post-actions), store **that** in the existing `queues` table.
Global defaults stay in TOML.

### Split "preferences" from "window state"

- **Preferences** (network, retries, proxy, theme, locale, clipboard monitor)
  live in `config.toml` and are owned by the daemon.
- **Ephemeral UI state** (window size/position, last tab, selected category,
  sort column, column widths) lives in a separate `ui-state.json` owned by the
  GUI process. It should not force a daemon reload or dirty the user's config.
  If multi-window support arrives, move it into SQLite at that point.

## 4. Target data flow

```
                 ┌──────────────────────────────┐
  GUI / CLI ───► │  MSG_CONFIG_GET_V1           │
  browser host   │  MSG_CONFIG_SET_V1 (patch)   │
                 │  MSG_CONFIG_CHANGED_V1 (evt) │
                 └──────────────┬───────────────┘
                                │
                     ┌──────────▼───────────┐
                     │ daemon ConfigStore   │
                     │ - immutable snapshot │
                     │ - validate + apply   │
                     │ - atomic persist     │
                     └──────────┬───────────┘
                                │
                    config.toml (0600, atomic replace)
```

Resolution order, lowest to highest:

1. Compiled defaults.
2. `config.toml` (`[downloads]`, `[retry]`, `[throttle]`, `[timeouts]`,
   `[proxy]`, `[ui]`, `[post_actions]`, `[security]`).
3. Environment overrides (`CDM_MAX_CONCURRENT`, `CDM_PROXY_URL`, ...). Mainly
   for CI, containers, and emergency recovery; documented and disabled for
   secrets by default.
4. One-shot CLI flags (`cdm --config PATH`, `cdm config set --runtime ...`).
5. Runtime IPC overrides that are explicitly not persisted (tests and embedding
   only).

Clients never read `config.toml` themselves. If the daemon is down, the settings
UI shows a read-only "daemon unavailable" state instead of editing a file it
cannot reliably reload.

## 5. Native paths

Add one platform module, `src/platform/paths.{c,h}`, and route every path
through it. The Rust client gets paths from `MSG_CONFIG_GET_V1` (or a dedicated
`MSG_PATHS_V1`) rather than reimplementing the rules.

| Purpose | Linux | macOS | Windows |
| --- | --- | --- | --- |
| Config | `$XDG_CONFIG_HOME/cdm` or `~/.config/cdm` | `~/Library/Application Support/cdm` | `%APPDATA%\cdm` |
| Data / DB | `$XDG_DATA_HOME/cdm` or `~/.local/share/cdm` | `~/Library/Application Support/cdm` | `%LOCALAPPDATA%\cdm` |
| Cache | `$XDG_CACHE_HOME/cdm` or `~/.cache/cdm` | `~/Library/Caches/cdm` | `%LOCALAPPDATA%\cdm\cache` |
| Runtime socket | `$XDG_RUNTIME_DIR/cdm` | per-user temp dir | named pipe / local socket |
| Logs | `$XDG_STATE_HOME/cdm` or `~/.local/state/cdm` | `~/Library/Logs/cdm` | `%LOCALAPPDATA%\cdm\logs` |

Rules:

- Provide `CDM_CONFIG_HOME`, `CDM_DATA_HOME`, `CDM_CACHE_HOME`,
  `CDM_RUNTIME_DIR` overrides for tests and portable mode.
- Keep `DOWNLOADMGR_ROOT` as the download/import sandbox; it is not a config
  location.
- Migrate the old `~/.local/share/cdm/config.toml` on first run: read it if the
  new path is absent, then write the new path. Do not delete the old file until
  a successful write.
- Create directories with `0700` and files with `0600`. On Windows, rely on
  ACLs but still avoid world-readable locations.
- Treat all internal paths as UTF-8 and convert to wide strings at the Windows
  syscall boundary; do not let `char *` windows-1252 assumptions spread.

Phase 3 implements this in `src/platform/paths.c`. `config.toml`, the
daemon database and log, and the IPC socket all consult the same module, so
`CDM_DATA_HOME` and the `cdm.portable` marker no longer leave the daemon
writing into `$HOME` while the CLI reads a different file.

## 6. Config file format

Add a version marker and keep the existing sections:

```toml
config_version = 1

[downloads]
max_concurrent = 3
default_directory = "/home/user/Downloads"
max_connections_per_download = 8
user_agent = "cdm/0.1"

[retry]
max_attempts = 5
base_delay_sec = 2
max_delay_sec = 60

[throttle]
max_speed_bytes_per_sec = 0

[timeouts]
connect_sec = 10
transfer_sec = 30

[proxy]
mode = 0            # 0 none, 1 http, 2 socks5
url = ""
username = ""
# password lives in the OS keyring; see §8

[ui]
clipboard_monitor = false
theme = "dark"      # system | light | dark
locale = "en"

[post_actions]
allow_shutdown = false
allow_sleep = false
allow_command = false

[security]
scanner_command = ""
scanner_args = ""
```

### Writer requirements

- Read the existing file, apply changed values, and write **all** known keys plus
  any unknown keys/sections that were present. A fixed `fprintf` list is not
  acceptable.
- Write to a temp file in the same directory, `fsync` it, rename over the
  target, then `fsync` the directory. Keep a `.bak` of the previous good file.
- Take an advisory file lock (Unix `flock`, Windows `LockFileEx`) so an
  out-of-band editor or import cannot race a UI save.
- Preserve unknown keys. Comments may be lost when the UI saves; document that
  and keep a comment-preserving path only if it is cheap. Do not silently drop
  settings.
- On parse failure, **do not reset the file**. Keep the last known-good config,
  return diagnostics to the client, and let `cdm config check` show the error.
  Invalid individual values fall back to defaults with a warning, but valid
  values around them should still load where safe.

Because `tomlc17` has a parser but no serializer, add a small generic TOML
emitter (string/int/double/bool/array/table) used by `config_save()`. Keep it in
`src/utils/config_write.c` with round-trip tests. Alternatively, if that proves
too costly, store a generated canonical file and move advanced overrides to a
separate `config.local.toml`; but a generic emitter is the cleaner long-term
choice.

## 7. One schema, two languages

Define the fields once, for example `config/schema.toml`:

```toml
[[field]]
key = "downloads.max_concurrent"
type = "integer"
default = 3
min = 1
max = 64
section = "General"
label = "Maximum concurrent downloads"
hot_reload = true
```

Each field also carries:

- `secret = true` for proxy password and anything else that must be redacted;
- `restart_required = true` for values that cannot be applied live;
- `since = 1` for schema migrations;
- optional platform availability.

Generate from it:

- the C validation/default table (an X-macro header is enough);
- the Rust `Settings` struct or at least its serde metadata and validation
  table;
- the `docs/config.md` reference table;
- a golden TOML fixture used by both C and Rust round-trip tests.

Hand-written UI labels can stay in the view layer. Do not generate the whole
GPUI form yet; generate the **data and validation** first. A later step can
expose `MSG_CONFIG_SCHEMA_V1` so the GUI renders new fields without a rebuild,
but only after the core API is stable.

Schema changes follow the same discipline as SQLite and IPC: bump
`config_version`, add a migration that reads the old key and writes the new one,
and keep reading the old name for at least one release.

## 8. Secrets

Proxy passwords and scanner arguments are the sensitive fields today. Cookies
and per-download auth already live in the database and are a separate
discussion.

Target:

- Store secrets in the OS keyring behind `src/platform/secrets.{c,h}`:
  libsecret on Linux, Keychain on macOS, Credential Manager/DPAPI on Windows.
- `config.toml` stores no secret value: `password = "@keyring"` (or omit it) and
  the daemon resolves it by service/account name.
- If the keyring is unavailable (headless systemd unit, locked session), fall
  back to the `CDM_PROXY_PASSWORD` environment variable, then to no password,
  and log a warning. Never block daemon startup on a keyring prompt.
- Return `has_password: true/false` from config GET. Only return the value on an
  explicit reveal request from the same-user socket.
- Redact secrets in logs, `cdm config list`, crash output, and exports. Keep
  `--include-secrets` as an explicit opt-in and still redact by default.
- Even before keyring support lands, set `0600` on the config file and document
  that the password is plaintext.

Status: the proxy password is keyring-backed on Linux (libsecret, when found at
build time), macOS, and Windows. `CDM_DISABLE_KEYRING=1` forces the plaintext
fallback for tests and headless recovery. Scanner arguments remain in the file
and are redacted from ordinary output/export; moving them to the keyring is not
part of Phase 3.

## 9. Apply semantics

Classify every setting:

- **Hot**: max concurrent, speed limit, retry delays, timeouts, proxy settings,
  clipboard monitor, user agent, theme (GUI-side).
- **New downloads only**: max connections per download and other values
  snapshotted when a download starts.
- **Restart required**: locale (CLI messages), DB path if it ever becomes
  configurable, autostart, anything that changes process-wide resources.

`MSG_CONFIG_SET_V1` returns which values applied, which need a restart, and any
warnings. The daemon replaces an immutable snapshot under a mutex and lets
readers keep the old snapshot until their operation finishes (RCU-style). Do not
mutate globals field by field while workers read them.

Workers should receive a config snapshot at the start of a download rather than
calling `config_get()` repeatedly. The bandwidth limiter can read the current
snapshot on each tick if live speed changes are required.

## 10. IPC API

Add new message types; never append fields to an existing wire struct. With the
current enum ending at 67:

| Type | Name | Payload |
| ---: | --- | --- |
| 68 | `MSG_CONFIG_GET_V1` | empty -> JSON snapshot |
| 69 | `MSG_CONFIG_SET_V1` | JSON patch -> JSON apply result |
| 70 | `MSG_CONFIG_SCHEMA_V1` | empty -> JSON schema metadata |
| 71 | `MSG_CONFIG_CHANGED_V1` | event: JSON snapshot or patch |

Use JSON for these messages. The protocol already uses JSON for add/queue and
browser offers, `cJSON` is vendored, and Rust already depends on `serde_json`.
JSON avoids native struct padding/ABI issues and makes adding a field safe.

Example request:

```json
{
  "base_version": 12,
  "set": {
    "downloads.max_concurrent": 5,
    "proxy.mode": 1,
    "proxy.url": "http://127.0.0.1:8080"
  }
}
```

Example reply:

```json
{
  "version": 13,
  "applied": ["downloads.max_concurrent", "proxy.mode", "proxy.url"],
  "restart_required": [],
  "warnings": [],
  "error": null
}
```

`base_version` prevents a stale GUI from overwriting a concurrent CLI change;
on mismatch return a conflict and let the client reload.

Keep `MSG_RELOAD_CONFIG` for backward compatibility and for "I edited the file
by hand, re-read it now". `cdm config edit` can open `$EDITOR`, then send that
message. Add an mtime check on a timer (portable) or a small watcher adapter
(inotify/FSEvents/ReadDirectoryChangesW) so external edits are picked up
without an explicit command.

Bump `IPC_PROTOCOL_VERSION`, update `docs/ipc.md` in the same change, and add
byte-level golden fixtures shared by the C and Rust tests.

## 11. CLI surface

```
cdm config path                 # print config/data/socket paths
cdm config get [KEY]            # full snapshot or one value
cdm config set KEY VALUE        # validate, persist, apply via daemon
cdm config unset KEY            # remove an override
cdm config list                 # effective values + source layer
cdm config check                # parse/validate without applying
cdm config edit                 # $EDITOR + reload
cdm config reset [--all]        # restore defaults, keep a backup
cdm config export/import FILE   # versioned, secrets redacted by default
```

`config set` should go through the daemon when it is running. `config edit` and
`config check` must work offline with the same file lock.

## 12. Settings UI

- Keep the current section grouping (General, Connections, Retries, Bandwidth,
  Proxy) and the shared text-edit model.
- Mark restart-required fields inline; do not silently pretend a value applied.
- Validate on blur and on save, with the same rules as the daemon. The daemon is
  still the authority.
- Show parse/validation diagnostics from the daemon instead of a generic error.
- Provide "Open config file" and "Reset to defaults" actions.
- Only expose settings that actually work. Apply the theme palette and system
  detection before exposing theme; expose locale only when the Rust UI has
  translations. The Rust client now exposes theme and keeps locale hidden.
- Add keyboard traversal (Tab/Shift+Tab), Enter to save, Escape to cancel, and
  accessible labels.
- Use native folder pickers through a platform adapter. On Linux, prefer the
  XDG desktop portal so Flatpak builds work; macOS and Windows use their native
  panels.
- Do not put settings in a modal that blocks reconnecting or blocks the queue;
  the current modal is acceptable, but the daemon connection must stay live
  behind it.

## 13. Migration plan

### Phase 0 — correctness and safety (small, low risk)

- Add `src/platform/paths.{c,h}` and use it in `config.c`, `daemon.c`, and
  socket/log paths.
- Make `config_save()` preserve unknown keys with a generic emitter, or at
  minimum stop claiming it round-trips.
- Explicit `0600` on the config file and temp file; `0700` on its directory.
- Keep the last known-good config on parse errors and expose the error.
- Fix the `docs/ipc.md` version drift.

### Phase 1 — one owner

Status: implemented. The C daemon owns the snapshot and writes `config.toml`
atomically; `cdm-gui` and `cdm config` use `MSG_CONFIG_GET_V1` /
`MSG_CONFIG_SET_V1`; `MSG_RELOAD_CONFIG` remains supported and now also emits
`MSG_CONFIG_CHANGED_V1`.

- Add `ConfigStore` in the daemon with an immutable snapshot and atomic swap.
- Add `MSG_CONFIG_GET_V1` / `MSG_CONFIG_SET_V1`.
- Move Rust `UiSettings` save/load to the IPC API; remove direct TOML writes
  from the GUI.
- Add `cdm config get/set/check/path`.
- Keep `MSG_RELOAD_CONFIG` working.

### Phase 2 — schema

Status: implemented. `config/schema.toml` is the source of truth;
`scripts/generate-config-schema.py` emits `src/utils/config_schema.h`,
`cdm-gui/src/config_schema.rs`, `docs/config.md`, and the shared
`tests/fixtures/config_golden.{toml,json}` pair. A C test parses the TOML
fixture and compares the daemon JSON with the JSON fixture; a Rust test parses
the same JSON fixture and round-trips the editable fields. `config_version` is
written at the document root, missing markers are treated as legacy and
migrated by the atomic writer, and a newer marker is refused with a diagnostic.

- Add `config/schema.toml` and generate C/Rust defaults, ranges, and docs.
- Add shared golden fixtures and a C↔Rust round-trip test.
- Add `config_version` and a migration hook.

### Phase 3 — secrets and platform

Status: implemented. `src/platform/secrets.{c,h}` uses libsecret on Linux
(optional at build time), Keychain on macOS, and Credential Manager on
Windows. The daemon writes `proxy.password = "@keyring"` when storage
succeeds, resolves the real value on load, and falls back to
`CDM_PROXY_PASSWORD` and then to no password. `CDM_DISABLE_KEYRING=1`
forces the plaintext/`0600` path for tests and headless recovery.

Linux keeps the packaged XDG desktop entry as the default autostart adapter
and adds an opt-in systemd user unit via `CDM_AUTOSTART_BACKEND=systemd`;
macOS writes a per-user LaunchAgent and Windows writes the per-user
`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value. `cdm.portable`
next to the executable routes config, data, cache, and state to a sibling
`cdm-portable/` tree; `CDM_CONFIG_HOME`, `CDM_DATA_HOME`, `CDM_CACHE_HOME`,
`CDM_STATE_HOME`, and `CDM_RUNTIME_DIR` override the platform defaults and
are shared by config, the daemon, logs, and IPC.

- Add `src/platform/secrets.{c,h}` and keyring support with env fallback.
- Add native autostart adapters (systemd user unit, LaunchAgent, Run key).
- Add the portable-mode marker and `CDM_CONFIG_HOME`.

### Phase 4 — polish

Status: implemented. The Rust client resolves `ui.theme` against the OS window
appearance, previews theme changes in the Settings dialog, and restores the
saved theme on cancel. `scripts/generate-config-schema.py` now also emits
`FieldMeta`/`FIELDS` so the dialog labels, ranges, and apply hints come from
`config/schema.toml`. `cdm config export FILE` writes a versioned,
settings-only JSON file with secrets omitted, and `cdm config import FILE`
validates the keys and applies the file through the daemon without touching
download history. `ui.locale` stays hidden in the Rust client: the Spanish
catalog covers the C CLI/browser strings, but the GPUI client has no translated
catalog yet, so exposing the setting would promise behavior it cannot deliver.

- Apply theme and system dark-mode detection; add locale only with real
  translations.
- Add schema-driven UI metadata if it has proven useful.
- Add a config import/export flow separate from download history.

Each phase should be shippable on its own. Phase 0 fixes user-visible bugs;
Phase 1 removes the split-brain class of bugs; Phase 2 prevents future drift.

## 14. Alternatives considered

| Option | Verdict |
| --- | --- |
| Settings inside the app bundle | Rejected. Bundles are read-only, shared, and replaced on update. Use native user config dirs. |
| SQLite `settings` table for everything | Rejected for global preferences: migration surface, no dotfile/CLI editing, couples startup to DB health. Use it for per-queue/per-category and UI state if those grow. |
| Windows Registry + macOS `NSUserDefaults` + GSettings | Rejected as canonical storage. Three implementations, poor headless/SSH story, hard to back up or diff. Optional mirror for autostart/theme later. |
| One JSON file instead of TOML | Rejected. TOML is already implemented on both sides and is friendlier to hand-edit. JSON would not remove the need for a serializer. |
| Let the GUI keep writing TOML directly | Rejected. It is the source of the split-brain and sandbox-path bugs. |
| Keep mutable globals and add more locks | Rejected. A snapshot swap is simpler to reason about and removes torn reads during reload. |

## 15. Related architectural improvements

Settings are a symptom of a few broader issues worth fixing in the same arc.

1. **Keep the C GUI removed.** The main Nuklear/SDL client has been deleted;
   `src/gui/` now contains only the browser confirmation popup and its SDL
   backend. Port that popup to Rust as the next UI step, then remove the
   remaining SDL/Nuklear/tinyfiledialogs stack so there is no second UI
   implementation to drift. Do not port new features twice.
2. **Generate or verify the IPC contract.** Hand-written encoders in C and
   decoders in Rust drift (`MSG_GET_DETAILS_V2` was added without a version
   bump and is now gated on daemon `version >= 2`). Add golden byte fixtures for
   every message and run them in both test suites. Consider a small schema for
   message payloads.
3. **Add a structured error model.** New messages should return a code and a
   message, not a bare `uint8_t`. Keep legacy replies unchanged.
4. **Complete the platform layer.** Missing adapters: paths, secrets, autostart,
   IPC transport (Unix socket vs Windows named pipe), native file dialogs,
   open/reveal, notifications, and process detachment. Keep OS calls out of
   `daemon/`, `engine/`, and GUI code.
5. **Fix daemon lifecycle assumptions.** `fork()` double-daemonization, Unix
   sockets, `flock`, and XDG paths are pervasive. `docs/platform-port.md`
   already lists these; do not add new settings code that deepens the coupling.
6. **Test strategy.** Add: C↔Rust config round-trip, malformed-config
   diagnostics, unknown-key preservation, atomic-write crash simulation,
   permission checks, concurrent save/reload, and a live daemon test for
   get/set/apply.
7. **Documentation.** Generate the config reference from the schema, and make
   the IPC version check part of CI (header vs docs vs HELLO).
