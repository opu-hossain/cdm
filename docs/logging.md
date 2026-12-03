# Logging architecture

Status: Phases 1–4 implemented, 2026-12-03
Scope: every cdm process and component (C daemon, C CLI, browser popup,
native host, Rust `cdm-gui`, browser extensions)

## 1. Decision

Keep logging in-tree and dependency-free on the C side. Extend
`src/utils/log.{c,h}` into a small logging library with:

- one record model shared by every process;
- four levels, per-category filtering, and thread-local context;
- a console sink and an owned, size-rotated file sink;
- a platform sink interface for `syslog`/`os_log`/Windows debug output later;
- configuration through `[log]` in `config.toml` plus `CDM_LOG_*` overrides;
- per-process log files, so no two processes ever share a file handle.

Do **not** add spdlog, log4c, zlog, or another third-party library. cdm is a
C11 project with a deliberately small dependency set, the required feature set
is modest, and the Windows/macOS sinks need platform-specific code anyway.
Do **not** replace logs with `syslog`/journald only: the CLI, native host,
browser popup, and GUI must remain debuggable without a system logger.

This keeps `LOG_DEBUG`/`LOG_INFO`/`LOG_WARN`/`LOG_ERROR` call sites working
while fixing the current design's real problems.

## 2. Goals and non-goals

Goals:

1. One predictable format that a human can read and a script can parse.
2. A user can raise verbosity for one subsystem without drowning in another.
3. Support can find logs without reading source or guessing paths.
4. Log files cannot leak credentials, cookies, signed query strings, or
   scanner arguments by default.
5. Logging works identically in a foreground daemon, a detached daemon, a
   browser-spawned host, and a GUI launched from a desktop file.
6. No per-record heap allocation on the hot path, and no logging-related
   crash in OOM or early-startup paths.
7. A future Windows/macOS port only replaces small platform adapters.

Non-goals:

- Distributed tracing, metrics, or OpenTelemetry.
- A log-viewer UI.
- Network log shipping.
- Logging from signal handlers or during process teardown after `log_close`.
- Making log messages part of the user-facing CLI contract (use `tr()` and
  `stderr` for that; logs are diagnostics).

## 3. Current state

Measured on 2026-12-03:

| Fact | Evidence |
| --- | --- |
| One implementation | `src/utils/log.c`, `src/utils/log.h` |
| Four levels | `LOG_DEBUG`, `LOG_INFO`, `LOG_WARN`, `LOG_ERROR` |
| ~200 log statements | 21 `.c` files; heaviest: `persistence/db.c` (32), `platform/ipc_socket.c` (29), `engine/engine_runner.c` (27) |
| One global sink | stderr when `log_path == NULL`, otherwise one `FILE *` |
| One global level | `g_min_level`; all categories share it |
| Fixed rotation | 5 MiB, one backup, `.1` |
| Daemon log path | `<data>/daemon.log` (`~/.local/share/cdm/daemon.log`) |
| CLI/native host | stderr only (`log_init(NULL, ...)`) |
| Rust GUI | three `eprintln!` calls; no log file, no log crate |
| Browser extensions | a few `console.error` calls; no shared helper |
| Dead debug level | `DM_DEBUG` is checked in `daemon.c` but is never defined by CMake, so normal builds never emit `LOG_DEBUG` |

`docs/settings-architecture.md` already reserves `CDM_PATH_STATE`
(`$XDG_STATE_HOME/cdm`, `~/Library/Logs/cdm`,
`%LOCALAPPDATA%\cdm\logs`) for logs, and `src/platform/paths.c` implements it.
The daemon does not use it. `README.md` and `docs/browser-integration.md`
still tell users logs live in the data directory; those docs are wrong for
the intended layout and will become wrong for the implementation too.

## 4. Problems to fix

Ranked by impact:

1. **No category control.** Debugging one download requires enabling debug
   for the whole daemon, including per-tick IPC and scheduler noise.
2. **Debug logging is unreachable.** `DM_DEBUG` is never set by the build
   system, so `LOG_DEBUG` is dead code in release and debug builds alike.
3. **No runtime level.** `log_init` is called before `config_init` in the
   daemon with a compile-time level. Nothing can change it without a restart.
4. **Inconsistent destinations.** daemon → file, GUI/native host/CLI →
   stderr. A browser-spawned native host has no visible stderr, so its
   failures are invisible.
5. **Wrong directory.** Logs go to the data directory; the designed location
   is the state directory. The README repeats the wrong location.
6. **Weak records.** No milliseconds, no UTC offset, no category, no request
   or download context, and `file` basename splitting only understands `/`.
7. **Rotation is approximate.** `ftell` on an append stream is not a reliable
   byte counter after external truncation; `rename` over an open file fails
   on Windows; only one backup is kept.
8. **Unsafe file permissions.** `fopen(path, "a")` creates `0644` under a
   typical umask. Logs contain local paths, URLs, and error details.
9. **Redaction is ad hoc.** `curl_client.c` hard-codes `[REDACTED]` for probe
   URLs; engine and IPC logs have no shared policy.
10. **One global mutex and a data race.** `g_min_level` is read outside the
    mutex while `log_init` can write it. `log_close` can race with a worker
    still logging during shutdown.
11. **Misleading macro comment.** `log.h` says arguments are not evaluated
    when filtered, but the macro evaluates them before `log_write` checks the
    level. Expensive formatting runs even when the record is dropped.
12. **Mixed diagnostics and user output.** `src/cli/cli.c` logs `LOG_WARN`
    for invalid flags and also prints translated text to stderr; logs must
    not be the only place a user can see an error, and user text must not
    depend on log configuration.
13. **No discovery path.** There is no `cdm log path`/`tail`, so support must
    know XDG rules and the daemon's actual (wrong) path.
14. **No tests for the real behavior.** `test_log.c` never triggers rotation
    and never checks filtering, permissions, format, concurrency, or
    reconfiguration.

## 5. Target architecture

```text
 call sites: LOG_INFO(...) / LOG_DEBUG(...)      (unchanged)
                    |
                    v
         src/utils/log.c  (record, filter, format, redaction hooks)
            |                        |
            |                        +--> context: pid, tid, thread fields,
            |                             source file:line, category
            v
     sink interface (src/platform/log_sink.h)
       |            |              |
   console       rotating file   native (future)
   (stderr)      (owned)         syslog / os_log / OutputDebugString
```

Rules:

- All diagnostics go through `LOG_*`. New code must not call `printf`,
  `fprintf(stderr, ...)`, `perror`, or `syslog` directly for diagnostics.
- User-facing CLI/GUI text stays on `stderr`/UI and uses `tr()`. It is not a
  log record. Code may do both only when the message is both actionable for
  the user and useful in a log; prefer a user message plus a separate
  `LOG_DEBUG` with technical detail.
- One process writes one file. Never share a log file between the daemon and
  a client. Rotation is then a private operation with no cross-process lock.
- Logging must be safe from any thread, but not from signal handlers.

### 5.1 Record model

A record has:

| Field | Text default | JSON key | Notes |
| --- | --- | --- | --- |
| timestamp | `2026-12-03T14:02:11.384+01:00` | `ts` | RFC 3339, local time, millisecond precision |
| level | `INFO` | `level` | `ERROR`, `WARN`, `INFO`, `DEBUG` |
| category | `engine` | `cat` | derived from source path unless overridden |
| process id | `pid=1234` | `pid` | decimal |
| thread id | `tid=5678` | `tid` | platform-printable value |
| context | `[download=42]` | `ctx` | zero or more `key=value` fields |
| source | `engine_runner.c:394` | `src` | basename and line |
| message | `Download complete: ...` | `msg` | one line, no trailing newline |
| extra fields | `k=v` | `fields` | optional, future |

Canonical text line:

```text
2026-12-03T14:02:11.384+01:00 INFO  engine pid=1234 tid=5678 [download=42] engine_runner.c:394 Download complete: /home/u/Downloads/file.iso
```

Canonical JSON line (`log.format = "json"`):

```json
{"ts":"2026-12-03T14:02:11.384+01:00","level":"INFO","cat":"engine","pid":1234,"tid":5678,"ctx":{"download":"42"},"src":"engine_runner.c:394","msg":"Download complete: /home/u/Downloads/file.iso"}
```

Formatting rules:

- Exactly one physical line per record. Embedded `\r`/`\n` in a message are
  replaced with spaces; do not strip the whole message.
- Truncate messages above 4 KiB with `...[truncated]` and increment an
  internal `truncated` counter. Never silently lose the whole record.
- Text is UTF-8. Escape control characters. JSON output uses valid JSON
  escaping and must be tested.
- No ANSI colour in files. Colour on a TTY only, behind `isatty` and
  `NO_COLOR`, and never in JSON.

### 5.2 Levels and categories

Keep exactly four levels. `DEBUG` already covers the heartbeat/frame-dump
use cases, and adding `TRACE` would create a second "very verbose" tier with
no consumer. `LOG_OFF` is a filter value, not a fifth severity.

Categories are derived from the source path so existing call sites need no
edits:

| Path prefix | Category |
| --- | --- |
| `src/daemon/` | `daemon` |
| `src/cli/` | `cli` |
| `src/core/` | `core` |
| `src/engine/` | `engine` |
| `src/persistence/` | `db` |
| `src/platform/` | `platform` |
| `src/native_host/` | `host` |
| `src/gui/` | `popup` |
| `src/utils/` | `utils` |
| `src/main.c` | `main` |
| anything else | `app` |

The derivation normalises both `/` and `\` and is unit-tested for Windows
paths. Match the `src/<component>/` segment anywhere in `__FILE__`, not only
at the start: CMake may pass an absolute path or a relative `../src/...`
path depending on the generator. A file may override the category with
`#define LOG_CATEGORY "..."` **before** including `log.h` if a finer split
becomes necessary (for example `ipc` vs `curl` inside `platform`), but do not
add categories speculatively.

The override must be compiled into the macro, not resolved only from
`__FILE__`. The header does this:

```c
/* log.h — must be visible before the LOG_* macros expand. */
#ifndef LOG_CATEGORY
#define CDM_LOG_CATEGORY_OVERRIDE NULL
#else
#define CDM_LOG_CATEGORY_OVERRIDE LOG_CATEGORY
#endif
```

A file that writes `#define LOG_CATEGORY "ipc"` after including `log.h` is a
bug: `CDM_LOG_CATEGORY_OVERRIDE` was already fixed to `NULL`. Document this
at the top of `log.h` and cover it with a compile-time test file that defines
the override before the include.

Filters use one string, parsed once:

```toml
[log]
level = "info"                       # default for all categories
categories = "engine=debug,ipc=warn" # optional per-category overrides
```

Resolution order for a record: explicit CLI flag > `CDM_LOG_LEVEL` /
`CDM_LOG` env > per-category config > global config > built-in default
(`INFO` for daemon/GUI/host, `WARN` for the browser popup, `INFO` for CLI).

Filter grammar: comma-separated `category=level` pairs, whitespace ignored,
unknown category names are accepted (forward compatibility) but logged once
at `WARN`. Invalid levels fail configuration validation with a clear message.

### 5.3 Public API

Keep the macro names. Replace the initialization API:

```c
typedef enum {
  LOG_ERROR = 0,
  LOG_WARN,
  LOG_INFO,
  LOG_DEBUG,
  LOG_LEVEL_COUNT
} LogLevel;

typedef struct {
  const char *level;       /* "error|warn|info|debug|off" */
  const char *categories;  /* "engine=debug,ipc=warn" */
  const char *file;        /* NULL = role default; "" = disable file sink */
  const char *format;      /* "text|json" */
  unsigned long long max_bytes;
  unsigned max_files;
  bool stderr_copy;        /* also write to stderr, e.g. foreground daemon */
} LogConfig;

typedef struct {
  const char *role;        /* "daemon", "gui", "host", "popup", "cli" */
  const LogConfig *config; /* NULL = role defaults + env overrides */
} LogInitOptions;

/*
 * Returns true when the requested sinks are active. If the file cannot be
 * opened, the console sink stays active and this returns false so the caller
 * can report the degradation; it never leaves the process with no sink.
 */
bool log_init(const LogInitOptions *options);
bool log_reconfigure(const LogConfig *config);
void log_close(void);

/*
 * `category_override` is NULL for the normal path-derived category, or the
 * value of a file-local LOG_CATEGORY. Both functions must use the same
 * resolution so the filter check and the emitted record agree.
 */
const char *log_category(const char *file, const char *category_override);
bool log_enabled(LogLevel level, const char *file,
                 const char *category_override);
void log_write(LogLevel level, const char *file, const char *category_override,
               const char *function, int line, const char *fmt, ...)
#if defined(__GNUC__) || defined(__clang__)
    __attribute__((format(printf, 6, 7)))
#endif
    ;

/* Context for the current thread, e.g. download id in engine workers. */
void log_context_set(const char *key, const char *value);
void log_context_clear(void);

const char *log_default_path(const char *role, char *out, size_t out_size);
LogLevel log_level_from_string(const char *s);
const char *log_level_name(LogLevel level);
```

Macros check the filter *before* evaluating arguments, and pass the
file-local override explicitly:

```c
#define CDM_LOG_IMPL(level, ...)                                              \
  do {                                                                        \
    if (log_enabled((level), __FILE__, CDM_LOG_CATEGORY_OVERRIDE))            \
      log_write((level), __FILE__, CDM_LOG_CATEGORY_OVERRIDE, __func__,       \
                __LINE__, __VA_ARGS__);                                       \
  } while (0)

#define LOG_DEBUG(...) CDM_LOG_IMPL(LOG_DEBUG, __VA_ARGS__)
#define LOG_INFO(...)  CDM_LOG_IMPL(LOG_INFO, __VA_ARGS__)
#define LOG_WARN(...)  CDM_LOG_IMPL(LOG_WARN, __VA_ARGS__)
#define LOG_ERROR(...) CDM_LOG_IMPL(LOG_ERROR, __VA_ARGS__)
```

`log_enabled` resolves the effective level once per call from the category
table (cheap string compare) and reads an atomic effective-level table.
`log_write` calls `log_category(file, override)` again; the function is
deterministic, so filtering and emission cannot disagree. The formatting
arguments are evaluated only when the record will be emitted. This preserves
every existing call site and fixes problem 11.

Thread safety:

- Effective levels are stored in `_Atomic` values; the filter check does not
  take the sink lock.
- The sink lock protects the `FILE *`, byte counter, rotation, and buffers.
- `log_close` sets a `closed` flag under the lock; late writers become no-ops
  instead of touching a freed `FILE *`.
- The log mutex is initialized before any record and is never used from a
  logging callback (no re-entrant logging).
- Thread context is `_Thread_local` (with an MSVC `__declspec(thread)`
  fallback), capped at four `key=value` slots, values copied into fixed
  buffers.

### 5.4 Sinks and files

C sinks:

| Sink | Behavior |
| --- | --- |
| console | `stderr`; line-buffered; used by CLI and tests, and optionally by a foreground daemon |
| file | owned `FILE *`; line-buffered; `O_APPEND`; `0600`; size rotation |
| native | `syslog(3)` on POSIX, `os_log` on macOS, `OutputDebugString`/Event Log on Windows; behind `src/platform/log_sink.h`, enabled with `CDM_LOG_NATIVE=1` |

File rotation:

- Defaults: 5 MiB per file, 5 files (`daemon.log` … `daemon.log.5`).
- Track `bytes_written` in memory, initialised from the file size on open, and
  add the bytes of each formatted record. Never call `ftell` per record.
- Rotate on the next record after the threshold: `fflush`, `fclose`, shift
  `.1`→`.2` … `.N-1`→`.N`, rename base→`.1`, reopen with append.
- On Windows, close every handle before renaming; retry a failed rename once,
  then continue logging in the existing file and emit a `WARN` about the
  rotation failure. Never crash or drop the record.
- Rotation applies to a single process's file only.

Open with owner-only permissions:

```c
/* POSIX. Do not test `fd` for truthiness: open() returns -1 on error and
 * 0 (STDIN_FILENO) is a valid descriptor, especially after daemonize()
 * closes stdin. */
int fd = open(path, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0600);
if (fd < 0)
  return false;

FILE *fp = fdopen(fd, "a");
if (!fp) {
  int saved_errno = errno;
  close(fd);
  errno = saved_errno;
  return false;
}

/* The mode argument only applies when the file is created. Tighten an
 * existing 0644 log left by an older cdm release; best effort. */
(void)fchmod(fd, 0600);
```

Use `_open`/`_fdopen` with `_S_IREAD | _S_IWRITE` on Windows and set binary
mode explicitly; the same `fd < 0` rule applies, because `_open` also
returns `-1`. Ensure the parent directory exists with
`cdm_path_ensure(CDM_PATH_STATE)` before opening. The log migration in §5.5
must preserve or re-apply `0600`; do not copy an old file with its old mode.

Flush policy: line-buffered by default; explicit `fflush` for `WARN` and
`ERROR` (and always on Windows, where `_IOLBF` is not fully supported); always
close on normal shutdown. Do not add an async queue in the first
implementation. A download manager is I/O bound; a synchronous write is
simpler, crash-safe, and fast enough. Revisit only with measurements.

#### Reconfiguration semantics

`log_reconfigure()` is not just "set the level". Implement it as one
operation under the sink lock, with this order:

1. Parse the new level map and the category filter into a temporary table.
   On a parse error, keep the old table, emit one `WARN` to the old sink
   *after releasing the sink lock*, and return `false` without touching the
   sink. Never call `log_write()` while holding the sink lock.
2. Swap the atomic effective-level table.
3. Update `max_bytes` and `max_files` in place. If the file's current size
   already exceeds the new `max_bytes`, rotate before the next record.
4. Resolve the target path. **Only** close and reopen the file when the
   resolved path actually changed (compare strings, not pointers). If the
   path is unchanged, keep the `FILE *`, byte counter, and rotation state.
5. If the new file cannot be opened, keep the previous sink and log a
   `WARN`; never leave the process with no file sink because a hot reload
   pointed at a bad path.
6. If the new configuration disables the file sink (`file == ""`), close it
   and continue with console output.

Lowering `max_files` from 5 to 2 must not leave `.3`, `.4`, `.5` behind
forever. Implement rotation with an explicit target count, in this order:

```text
target = max_files
close(base)
if target == 0: remove(base); open(base); return
unlink(base.target)                      # oldest slot falls off
for i = target-1 down to 1:
    rename(base.i, base.(i+1))
rename(base, base.1)
open(base, append)
for n = target+1 while base.n exists:    # clean up files from a larger old limit
    unlink(base.n)
```

The cleanup loop after reopening is essential: it removes backups left by a
previous `max_files` that the shift loop never touches. Best effort only;
a failed unlink is a `WARN`, not a fatal error. Never delete `base` except in
the `target == 0` case. When `max_bytes` is lowered below the current size,
rotate once and leave the oversized `.1` alone; do not split an existing
file.

`format` is restart-only: if `log_reconfigure()` receives a different format
than the active one, keep the active formatter and log one `WARN`. Swapping
text/JSON mid-file makes `cdm log tail` and support parsing fragile.

Stage transitions must be explicit:

- Stage 1 (before `config_init`): console sink only, level from
  `CDM_LOG_LEVEL` or `INFO`.
- Stage 2 (before `daemonize()` redirects stdio): resolve the role path and
  open the file, so startup failures are durable. If `stderr_copy` is false,
  drop console output only after the file open succeeds.
- Stage 3 (after `config_init`): apply `[log]` through
  `log_reconfigure()`; the path is normally unchanged, so the handle stays
  open.

A file-open failure keeps the console sink and must be visible on stderr
when stderr is still attached.

`log_close()` is idempotent, takes the sink lock, sets `closed`, flushes and
closes the file, and never frees the mutex. A second call is a no-op.
`log_init()` clears `closed` so tests and a restarted daemon can reinitialize
in the same process. Do not call `log_close()` and then keep logging from
worker threads expecting records; late records are intentionally dropped.

### 5.5 Paths and per-process roles

Add `cdm_path_state_file(name, out, size)` next to `cdm_path_data_file`, then:

| Process | Default destination | Console |
| --- | --- | --- |
| `cdm daemon` | `<state>/daemon.log` | stderr when `CDM_FOREGROUND=1` or a TTY |
| `cdm cli` | no file | stderr |
| `cdm native-host` | `<state>/native-host.log` | stderr if present |
| `cdm browser-popup` | `<state>/browser-popup.log` at `WARN` | stderr if present |
| `cdm-gui` | `<state>/gui.log` | stderr in debug builds |
| Rust tests / C tests | no file | stderr |
| browser extensions | browser console | n/a |

The daemon currently logs to `<data>/daemon.log`. On first start after the
change, if `<state>/daemon.log` does not exist and the old file does, rename
it (fall back to copy if rename fails) and log one `INFO` line describing the
move. Keep reading the old path for one release, then remove the fallback.

`CDM_LOG_FILE` overrides the destination for any process; `CDM_LOG_STDERR=1`
adds a stderr copy; `CDM_LOG_NATIVE=1` also sends records to `syslog`/`os_log`
(or `OutputDebugString` on Windows); `CDM_LOG_EVENTLOG=1` adds Windows Event
Log output; `CDM_LOG_FORMAT=json` selects JSON; `CDM_LOG_LEVEL=debug` sets the
global level. Environment overrides exist for tests, containers, and support
requests, not as the primary user interface.

### 5.6 Configuration

Add a `[log]` section to `config/schema.toml`, then regenerate
`src/utils/config_schema.h`, `cdm-gui/src/config_schema.rs`, and
`docs/config.md` with `python3 scripts/generate-config-schema.py`.

| Key | Type | Default | Values | Apply |
| --- | --- | --- | --- | --- |
| `log.level` | string | `info` | `error`, `warn`, `info`, `debug`, `off` | hot |
| `log.categories` | string | empty | `name=level` list | hot |
| `log.format` | string | `text` | `text`, `json` | restart |
| `log.max_size_mb` | integer | 5 | 1..100 | hot |
| `log.max_files` | integer | 5 | 1..20 | hot |

All five keys except `log.format` are hot: `apply_config()` and the IPC
`config apply` path call `log_reconfigure()` after the snapshot swap. The
implementation notes in §5.4 apply, including the rule that a changed
`max_files` cleans up excess backups on the next rotation and an unchanged
path keeps the open handle. Do not treat a hot reload as an excuse to reopen
the file on every config change.

The daemon must initialise logging in three explicit stages:

1. bootstrap the console sink with `CDM_LOG_LEVEL` (or `info`) before config;
2. resolve the state directory and open the role file before `daemonize()`
   redirects stdio, so lock, path, and startup failures reach the file;
3. after `config_init`, call `log_reconfigure()` with the loaded `[log]`
   values and the role file path.

Stage 2 is what fixes early-daemon failures currently written to `/dev/null`.
Keep the pre-daemonize stderr copy for interactive starts. If the file cannot
be opened, continue with the console sink instead of failing startup.

Adding optional keys is backward compatible, but bump `config_version` to 2
so the generated docs and migration story stay explicit. Existing files are
migrated by the current writer, which adds missing keys, and older binaries
will correctly refuse the newer version rather than guess.

### 5.7 Redaction policy

Centralise in `src/utils/redact.{c,h}` (or `log_redact.c` if no other module
needs it) and use it at the call site; do not attempt magic in the logger.

Always redact:

- URL userinfo, query string, and fragment (`log_redact_url`), preserving
  scheme, host, port, and path. This covers signed S3/CDN URLs.
- `Authorization`, `Cookie`, `Set-Cookie`, `Proxy-Authorization` values.
- `proxy.password`, keyring material, and scanner arguments when
  `security.scanner_args` is marked secret.
- Browser offer payloads: log offer IDs, hosts, and status, not URLs or
  headers. `docs/browser-integration.md` already promises this.

Never log raw request headers, cookies, or response bodies. Add a unit test
that feeds a signed URL, an `Authorization` value, and scanner arguments
through the redaction API and asserts the secret substrings are absent.

### 5.8 Cross-platform notes

The C core must compile on Windows without Unix headers:

- Timestamp: `timespec_get(&ts, TIME_UTC)` for milliseconds; use
  `ts.tv_sec` for the wall clock and `ts.tv_nsec / 1000000` for the
  millisecond field. Convert local time through a `cdm_localtime()` wrapper
  in `src/platform/` (`localtime_r` on POSIX, `localtime_s` /
  `_localtime64_s` on Windows).
- UTC offset: one helper, never `strftime("%z")` or `%Z`. `%z` is
  `+0100` on Windows but `+0100`/`+01:00` varies by C library, and `%Z` is a
  locale-dependent abbreviation, not an offset.
  - POSIX: use `tm.tm_gmtoff` when the platform exposes it (glibc, BSD,
    macOS); otherwise compute
    `offset = difftime(mktime(&local_tm), mktime(&utc_tm))` from
    `localtime_r`/`gmtime_r` and reject a `time_t` of `-1`.
  - Windows: `_get_timezone(&tz_seconds)` returns seconds west of UTC;
    apply `offset = -tz_seconds + (local_tm.tm_isdst > 0 ? 3600 : 0)`.
  - Validate the result is within `-12:00`..`+14:00`; if any call fails,
    fall back to UTC fields and a literal `Z`. Format as
    `%c%02d:%02d` so POSIX and Windows produce `+01:00`/`-05:00`, never
    `+0100`.
  - Test both sides with `TZ=America/Los_Angeles` around a DST boundary and
    with a fixed `TZ=UTC`, and assert the same bytes from the C and Rust
    formatters for a fixed timestamp.
- Path basename: split on both `/` and `\`.
- File open/rotation: platform helpers as described above; never assume
  `rename` can replace an open file.
- Thread ids: `dm_current_thread_id()` already abstracts this; keep it.
- Console: UTF-8 output; set the Windows console to UTF-8 or write wide
  characters in the native sink. Keep the core writing UTF-8 bytes.
- Process role paths: all go through `paths.c`, which already has Linux,
  macOS, and Windows branches.
- `syslog` is POSIX; macOS uses `os_log`; Windows uses debug output plus an
  optional Event Log adapter. These are Phase 4 adapters behind one interface.

### 5.9 Rust GUI

Use `tracing`, but **do not use `tracing-appender`'s rolling appender** and do
not accept the default `tracing_subscriber::fmt` layout. Both break the
one-format/one-discovery rule:

- `rolling::daily("…", "gui.log")` produces `gui.log.2026-12-03`; the C side
  produces `gui.log` plus `.1`..`.5`. `cdm log tail` and support scripts
  would need two glob/parse paths.
- The default fmt layout puts fields in a different order and uses a
  different timestamp/target spelling than §5.1.

Dependencies:

```toml
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter"] }
serde_json = "1.0"          # already a dependency; used for JSON records

[target.'cfg(unix)'.dependencies]
libc = "0.2"               # localtime_r, tm_gmtoff, gettid, pthread_threadid_np

[target.'cfg(windows)'.dependencies]
windows-sys = { version = "0.59", features = ["Win32_System_Threading"] }
```

Do not add the `time` crate just to format a timestamp. Its `now_local()`
can fail in multithreaded processes, which would make the Rust formatter emit
`Z` while C emits `+01:00`. Build the timestamp from the same `struct tm`
fields C uses and format it with `write!`; this also removes a dependency and
makes the golden fixture exact.

Implement two small pieces in `cdm-gui/src/logging.rs`, both unit-tested:

1. **`CdmFormat` implements `FormatEvent`** and builds the exact §5.1 record:

   ```rust
   impl<S, N> FormatEvent<S, N> for CdmFormat
   where S: Subscriber + for<'a> LookupSpan<'a>, N: for<'a> FormatFields<'a> + 'static
   {
       fn format_event(&self, ctx: &FmtContext<'_, S, N>, mut w: Writer<'_>,
                       event: &Event<'_>) -> fmt::Result {
           let ts = cdm_timestamp();           // local tm + millis + offset
           let meta = event.metadata();
           write!(w, "{} {:<5} {} pid={} tid={} ",
                  ts, level_name(meta.level()), category(meta.target()),
                  std::process::id(), platform_tid())?;
           write_ctx(&mut w, ctx, event)?;      // [download=42] from spans
           write!(w, "{}:{} ", basename(meta.file().unwrap_or("?")),
                  meta.line().unwrap_or(0))?;
           write_message(&mut w, event)         // message + fields, JSON-aware
       }
   }
   ```

   Requirements for the formatter:

   - `cdm_timestamp()` calls `localtime_r` (Unix) or `localtime_s` (Windows),
     copies `tm_year/mon/mday/hour/min/sec` and
     `tv_nsec / 1_000_000`, computes the offset with `tm_gmtoff` on Unix or
     `_get_timezone` + `tm_isdst` on Windows (declare the CRT function with
     `extern "C"` if the bindings do not expose it), and formats
     `YYYY-MM-DDTHH:MM:SS.mmm+HH:MM` manually. On failure, emit UTC and `Z`.
     This is the same algorithm and fallback as §5.8; do not use
     `OffsetDateTime::now_local()`.
   - `category()` maps targets: `cdm_gui::ipc` → `gui.ipc`,
     `cdm_gui::model` → `gui.model`, `cdm_gui::ui` → `gui.ui`,
     `cdm_gui::daemon` → `gui.daemon`, everything else → `gui`.
   - `platform_tid()` uses `libc::gettid()` on Linux,
     `pthread_threadid_np` on macOS, and `GetCurrentThreadId()` on Windows;
     do not use `std::thread::ThreadId`, whose `ThreadId(7)` spelling breaks
     the numeric `tid=` field.
   - `level_name()` maps `TRACE` to `DEBUG` (the project has four levels) and
     emits uppercase names.
   - `write_ctx()` reads span fields named `download`, `offer`, and `cmd`
     from `event_scope`; emit no brackets when empty.
   - `write_message()` implements the same 4 KiB truncation and
     newline-replacement as C. For `format = json`, serialize the same record
     with `serde_json` (already a dependency) using the §5.1 keys; do not
     hand-build JSON.
   - Use one shared `Record` struct for text and JSON so the two renderers
     cannot drift.

2. **`RotatingWriter` implements `MakeWriter`** with the C scheme:

   - `<state>/gui.log`, 5 MiB, 5 backups, same `.1`..`.5` names.
   - One `Arc<Mutex<Sink>>`; count bytes, never stat per record.
   - Rotate before the record that would exceed the limit; close before
     rename; delete the overflow `.N` then shift, exactly as §5.4.
   - Return a writer that flushes on `WARN`/`ERROR` and relies on
     line-buffered/flush-on-drop for the rest.
   - Lowering `max_files` also removes `N > max_files` on the next rotation.

Path resolution must match `paths.c`, including `CDM_STATE_HOME`, the
portable `cdm.portable` marker, and the macOS/Windows defaults. Add a shared
golden table (Linux/macOS/Windows × normal/portable/env override) to both the
C and Rust tests; do not maintain a second config parser. `CDM_LOG_FILE`
overrides the path and `CDM_LOG_FORMAT=json` selects JSON.

Other rules:

- Initialise once in `main` before GPUI starts, but do not lose pre-init
  panics: install the panic hook first, then the subscriber.
- A panic hook writes directly to the log file with `CdmFormat` (or the same
  rendering functions), not through the tracing dispatcher; a panic may hold
  a tracing lock. Include the panic location and backtrace availability.
- `EnvFilter` from `CDM_LOG`/`RUST_LOG`; translate `log.categories` entries
  for `gui.*` to tracing targets (`gui.ipc=debug` → `cdm_gui::ipc=debug`) at
  startup. Global `log.level` maps `off` to no subscriber. If live reload is
  wanted, use `tracing_subscriber::reload`; do not rebuild the file sink.
- Replace the three `eprintln!` calls in `daemon.rs` and `ui/mod.rs` with
  `tracing::warn!`/`error!`; keep user-visible dialog errors in the model.
- Do not log IPC payloads, cookies, or URLs; log message type, length,
  request outcome, and download id.

The GUI must not read `config.toml` directly (project rule). It can apply
`log.level`/`log.categories` from the daemon config it already fetches, or
simply honour env and its own default until the config IPC exposes the field.
Do not add a second config parser.

### 5.10 Browser extensions

Add the same tiny helper to `browser/chromium` and `browser/firefox`:

```js
const cdmLog = {
  debug: (...args) => cdmLog._enabled && console.debug("cdm[sw]", ...args),
  info:  (...args) => console.info("cdm[sw]", ...args),
  warn:  (...args) => console.warn("cdm[sw]", ...args),
  error: (...args) => console.error("cdm[sw]", ...args),
};
```

- `_enabled` comes from an Options checkbox ("Verbose extension logs"),
  stored in `chrome.storage`/`browser.storage`, off by default.
- Never log URLs, cookies, headers, or offer payloads; log offer IDs, hosts,
  and state transitions.
- Keep both extensions in sync; the CMake manifest checks already enforce
  required scripts, and a test can assert the helper exists in both.

## 6. User-facing discovery

Add a read-only CLI surface (no daemon required where possible):

```text
cdm log path                 # print every role's log path + whether it exists
cdm log tail [-n N] [-f]     # tail the daemon log, default 50 lines
cdm log level                # show effective global and per-category levels
```

`cdm log level <level>` is optional and should go through
`cdm config set log.level` rather than inventing a second persistence path.
Also document `CDM_LOG_LEVEL=debug cdm daemon` for a one-off foreground run.

For support, `cdm doctor` prints version, platform, paths, daemon status, config
health, native-sink availability, and the last 100 daemon log lines. The GUI
has an equivalent "Copy diagnostics" action.

### 6.1 Pre-coding trap checklist

Read this before Phase 1. Each item is a real failure mode that the prose
above may be read past too quickly.

- [ ] **Never test a POSIX fd for truthiness.** `open()` returns `-1` on
  error and `0` is a valid descriptor (stdin is closed after `daemonize()`).
  Use `fd < 0`; on `fdopen()` failure, `close(fd)` and preserve `errno`.
  The same rule applies to `_open` on Windows. Also `fchmod(fd, 0600)`
  after opening: the mode argument does not fix an existing `0644` file.
  See §5.4.
- [ ] **`log_reconfigure()` is a full sink update, not just a level set.**
  Apply `max_bytes`/`max_files` under the lock; rotate immediately if the
  current size already exceeds the new limit; delete `.N` above the new
  `max_files` on the next rotation. Reopen the file only when the resolved
  path changed. Keep the old sink on open failure. `format` is restart-only.
  Handle the console→file transition without dropping logs. See §5.4 and
  §5.6.
- [ ] **Pass `LOG_CATEGORY` through the macro.** `log_enabled()` alone with
  `__FILE__` ignores a file-local override. The header must compile
  `CDM_LOG_CATEGORY_OVERRIDE` to `NULL` or `LOG_CATEGORY` **before** the
  macros expand, and the macro must pass it to both `log_enabled()` and
  `log_write()`. `#define LOG_CATEGORY` after `#include "log.h"` is a bug.
  See §5.2 and §5.3.
- [ ] **Do not rely on `strftime("%z")` for the offset.** Windows and POSIX
  differ; compute the offset once (`tm_gmtoff`, `_get_timezone` + DST, or
  the `mktime` difference), validate the range, format `+HH:MM`, and fall
  back to `Z`. Tests must pin identical bytes on both platforms. See §5.8.
- [ ] **Do not use `tracing-appender` daily files or the default fmt
  layout.** They produce `gui.log.YYYY-MM-DD` and a different line shape.
  Implement `CdmFormat` and `RotatingWriter` so `gui.log` is byte-for-byte
  compatible with `daemon.log` (same `tid=`, `cat=`, `src=`, `ctx=`
  conventions). See §5.9 and §11.

## 7. Implementation phases

Each phase is independently shippable. Run the full suite
(`cmake --build build && ctest --test-dir build --output-on-failure`) and
`cargo fmt --check && cargo clippy && cargo test` inside `cdm-gui/` where
relevant.

### Phase 1 — core library and configuration (1–2 days)

- Extend `LogConfig`/`LogInitOptions`; keep `LOG_*` macros and add the
  pre-evaluation filter check with the `CDM_LOG_CATEGORY_OVERRIDE` plumbing.
- Add category derivation, per-category levels, atomic effective levels,
  three-stage init/reconfigure, thread context, 4 KiB truncation, RFC 3339
  timestamps with milliseconds and `+HH:MM`/`Z` offsets, and both-separator
  basenames.
- Rework the file sink: `fd < 0` checks, `close()` on `fdopen` failure,
  `0600` creation, state-directory path, byte counter, N-file rotation,
  Windows-safe close/rename, no per-record `ftell`.
- Implement the text and JSON renderers from one record struct, so
  `log.format` is usable from the first phase.
- Add `[log]` fields to `config/schema.toml`, regenerate artifacts, bump
  `config_version` to 2, validate values, and call `log_reconfigure()` on
  load and on IPC apply. Reconfiguration must update limits, clean up excess
  backups on the next rotation, and avoid reopening an unchanged path.
- Add `cdm_path_state_file`, migrate the daemon log, and update
  `README.md`, `docs/browser-integration.md`, and `docs/settings-architecture.md`.
- Update callers of `log_init` (daemon, main, native host, tests).

Acceptance:

- `LOG_DEBUG` is reachable at runtime with `[log] level = "debug"` and
  `CDM_LOG_LEVEL=debug`; no rebuild define is needed.
- `engine=debug` produces engine debug lines and suppresses IPC debug lines.
- `daemon.log` exists under `<state>` with mode `0600`, RFC 3339 timestamps,
  category, and rotation at a test-configured size.
- The old `<data>/daemon.log` is migrated once and the move is logged.
- New unit tests cover filter parsing, category derivation (`/` and `\`),
  level precedence, `LOG_CATEGORY` before/after-include behavior, format
  escaping (text and JSON), truncation, file mode, real rotation, lowering
  `max_files`, unchanged-path reconfigure, console→file transition, open
  failure fallback, concurrent writers, and `log_close` during writes.
- A test opens the log in a process whose stdin is closed and asserts the
  sink still works (covers the `fd == 0` trap).
- Timestamp tests pin the same `TZ` cases on POSIX, including a DST boundary,
  and produce `+HH:MM`, never `+HHMM`.
- Existing `test_log.c` rotation test actually writes beyond the threshold.

### Phase 2 — call-site hygiene and context (2–3 days)

- Add thread context in the engine worker entry point (`download=<id>`) and
  clear it when the task ends. Add `offer=<id>` in the native host and
  `cmd=<name>` in the CLI where it helps.
- Remove trailing `\n` from all log format strings (~19 call sites) now that
  the logger owns line termination.
- Replace ad-hoc URL redaction with `log_redact_url`; audit every log call
  that receives a URL, header, cookie, or scanner argument.
- Convert `fprintf(stderr, ...)` diagnostics in `daemon.c`,
  `daemon_autostart.c`, and `cli.c` into user messages plus debug logs where
  they are not already user-facing.
- Make `log_init` failure visible: fall back to stderr, emit one warning, and
  never silently disable logging.
- Add `cdm log path` and `cdm log tail`.

Acceptance:

- A download's lines carry `[download=42]` without editing each call site.
- Rotated logs contain no signed query strings, cookies, proxy passwords, or
  scanner arguments (grep-based test plus unit tests).
- `ctest` passes with no new compiler warnings.

### Phase 3 — remaining processes (2–3 days)

- C native host: file sink at `<state>/native-host.log`, stderr copy when
  available, `WARN` default.
- Browser popup: file sink at `<state>/browser-popup.log`, `WARN` default.
- Rust GUI: add `tracing` + `CdmFormat` + `RotatingWriter` (not
  `tracing-appender`), `gui.log` with the same `.1`..`.5` names and byte
  limit, a panic hook that bypasses the dispatcher, env/category filters,
  replacement of `eprintln!`, and a startup line with version and daemon
  status.
- Add a golden-format fixture shared by the C and Rust tests: one fixed
  record rendered by both must be byte-identical (PID/TID substituted).
- Browser extensions: shared `cdmLog` helper and an opt-in verbose toggle in
  both implementations.

Acceptance:

- Killing the daemon while the GUI is open leaves a `gui.log` explaining the
  disconnect; the native host leaves a file after a failed install.
- `cargo fmt --check`, `cargo clippy`, and `cargo test` pass.
- Both extension manifests still validate at configure time and the helper
  is covered by a small test.

### Phase 4 — platform sinks and polish (implemented)

- Implement `src/platform/log_sink.h` with POSIX `syslog`, macOS `os_log`,
  and Windows `OutputDebugString` plus optional Event Log.
- Add `cdm doctor` and a "copy diagnostics" GUI action.
- `SIGHUP` reopens the active file for logrotate users; no second rotation
  mechanism is added.
- No async ring buffer: measurements do not show logging blocking the download
  path.

## 8. Testing strategy

Add to `tests/test_log.c` (Criterion) and `tests/CMakeLists.txt`:

1. Level filtering per category and default, including `off`.
2. Filter parser: empty, whitespace, unknown names, invalid levels.
3. Category derivation from POSIX and Windows paths, including absolute,
   relative `../src/...`, and backslash-separated inputs.
4. Format: RFC 3339 shape, PID/TID presence, one line per record, embedded
   newline replacement, truncation marker.
5. JSON: valid escaping for quotes, backslashes, control characters, UTF-8.
6. File mode `0600` on POSIX, including tightening a pre-existing `0644`
   file; skip the mode assertion on Windows.
7. Real rotation with `max_bytes = 1024`: correct number of backups, oldest
   removed, no data loss at the boundary.
8. Reconfigure while a writer thread is active; no torn lines.
9. `log_init` failure (unwritable path) falls back to stderr and returns a
   clear status.
10. Thread context isolation and clearing.
11. Redaction: signed URL, userinfo, `Authorization`, scanner arguments.
12. Descriptor handling: close stdin, open the log, and assert the file sink
    works; simulate `fdopen` failure and assert the descriptor is closed.
13. Reconfigure: change `max_bytes` downward with a full file; confirm an
    immediate rotation. Lower `max_files` from 5 to 2 and confirm `.3`..`.5`
    disappear after the next rotation. Reconfigure with the same path and
    confirm the inode/handle is unchanged.
14. Category override: a dedicated test TU defines `LOG_CATEGORY "ipc"`
    before `log.h`, emits a record, and asserts `cat=ipc`; a second TU
    defines it after the include and is documented as unsupported (omit it
    or assert the default category, never rely on the late define).
15. Timestamp offsets: fixed `TZ=UTC` yields `Z` or `+00:00` consistently;
    `TZ=America/Los_Angeles` yields `-07:00`/`-08:00`; the string never
    contains `+0000` or a timezone abbreviation.
16. Shared golden record: C and Rust render the same fixed event to
    byte-identical text after substituting PID/TID.

Use a temporary directory provided by Criterion rather than hard-coded
`/tmp/test_log.log`, so the test is portable. Add
`tests/test_log_redaction.py` only if a C test cannot comfortably cover the
policy; prefer C.

Python integration tests can assert that a foreground daemon writes the
startup line to the configured state path and that `cdm log path` matches it.
A Rust test can assert that GUI log initialisation creates its file, that a
forced rotation produces `.1`..`.5` (not date suffixes), and that the
formatter output matches the golden fixture.

## 9. Compatibility and migration

- `LOG_*` macro names, function names used by tests, and the four-level enum
  values remain compatible. Only `log_init` changes signature; there are 9
  call sites across 3 source files (`daemon.c`, `main.c`, `main_host.c`) and
  4 test files.
- Existing `daemon.log` content is plain text and remains readable; no binary
  format is introduced.
- Config is additive. Bump `config_version` to 2; the writer migrates old
  files. Older binaries refuse the newer file, which is the intended
  behavior.
- JSON output is opt-in; text remains the default so existing scripts and
  user habits keep working.
- The log location moves from data to state. Update `README.md`,
  `docs/browser-integration.md`, and any test fixture paths. `docs/settings-
  architecture.md` already documents the target.
- Do not add fields to IPC wire structs for logging. If the GUI needs the
  daemon's log level, it reads the existing config JSON.

## 10. Risks and mitigations

| Risk | Mitigation |
| --- | --- |
| Log volume from `platform`/`db` at debug | Per-category filters, default `INFO`, 5 MiB x 5, documented `CDM_LOG_LEVEL` |
| Secret leakage | Default redaction helpers, audit in Phase 2, tests with sentinel strings, code review checklist |
| Rotation failure on Windows/open handles | One writer per file, close before rename, retry once, warn and continue |
| `log_close` during shutdown while workers run | Atomic `closed` flag; late writes become no-ops; stop workers before close where possible |
| Performance regression | No heap allocation per record, no `ftell`, pre-evaluation filter; measure only if needed |
| Config schema churn | Additive keys, regenerate all artifacts in one command, bump version once |
| Two GUI/daemon writers to one file | Separate role files; never point both at the same path by default |
| Tests depend on `localtime` | Pin format assertions to shape, or run with a fixed `TZ`; keep UTC fallback |

## 11. Alternatives considered

| Option | Verdict |
| --- | --- |
| Add spdlog/zlog/log4c | Rejected: C++/extra dependency, still needs platform sinks, more surface than the project needs. |
| Keep the current single file and just add levels | Rejected: does not fix category noise, native host/GUI blindness, permissions, or rotation. |
| Log only to journald/syslog | Rejected: CLI and browser host need portable files; syslog is absent or unreliable in containers/desktops. |
| Per-module log files | Rejected: correlating a download across engine/db/ipc becomes harder; categories solve filtering without splitting files. |
| JSON as the only format | Rejected: hurts day-to-day human debugging and support pastes; keep opt-in JSON. |
| Async logging queue immediately | Rejected: complexity and shutdown loss for a workload dominated by network I/O; revisit with measurements. |
| Let the Rust GUI and C core use entirely different formats | Rejected: support and tests should read one format; share the text/JSON schema and the byte-level golden fixture. |
| `tracing-appender` daily files for the GUI | Rejected: `gui.log.YYYY-MM-DD` does not match `gui.log` + `.1`..`.5`, breaks one tail/rotation story, and the default fmt layout differs. Use `CdmFormat` + `RotatingWriter`. |

## 12. Definition of done

- Every process writes to a documented, owner-only destination or explicitly
  to stderr.
- `LOG_DEBUG` is usable in production diagnostics without a rebuild.
- One line format, one redaction policy, one discovery command.
- C and Rust produce byte-identical records for the same event, and both use
  `name.log` + `.1`..`.N`, never date-suffixed file names.
- The log path in code, docs, tests, and `cdm log path` agree.
- `ctest`, Rust checks, and the release metadata job pass with no new
  warnings and no stray files.
