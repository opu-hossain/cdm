# cdm-gui cross-platform guardrails

Status: Linux (X11 + Wayland) is the supported runtime; macOS and Windows
remain port targets. This page records where platform differences are allowed
to live so the UI and model stay portable.

## Seams

| Concern | Owner | Rule |
|---|---|---|
| Desktop opener (`open file`, `open folder`, release notes) | `cdm-gui/src/platform.rs` | The only UI-facing `target_os` branch. Linux uses `xdg-open`, macOS uses `open`; Windows is inert until a ShellExecute backend is added. |
| Local daemon transport and socket path | `cdm-gui/src/ipc/transport.rs` (+ `transport/unix.rs`, `transport/unsupported.rs`) | `IpcClient` holds a boxed `Transport` (`Read + Write + Send`). Unix uses `AF_UNIX`; Windows will add a same-user named pipe or loopback endpoint here. |
| Daemon lifecycle and IPC retries | `cdm-gui/src/daemon.rs` | Speaks only `IpcClient`; never imports `UnixStream` or a platform path. |
| Native menus and shortcuts | `cdm-gui/src/ui/actions.rs` | `secondary-` bindings resolve to Command on macOS and Ctrl elsewhere via GPUI. Native menus are installed before the first window and rebuilt if the keymap changes. |
| Appearance and theme | `cdm-gui/src/theme.rs`, `ui/theme_bridge.rs` | OS appearance is observed through GPUI; the product palette is the source of truth. |
| Fonts and icons | `cdm-gui/src/ui/mod.rs` | Inter and JetBrains Mono are embedded; GPUI Kit assets are installed through `.with_assets(...)`. No font discovery or icon path is platform-specific. |

`src/ui/` and `src/model/` must not contain `cfg(target_os = ...)`,
`cfg(unix)`, `cfg(windows)`, `$HOME`, `XDG_*`, `UnixStream`, or process
spawning. CI enforces the first four with a grep gate; tests cover the rest.

## Keyboard and menus

- Shortcuts use GPUI's `secondary-` modifier mapping, not paired `cmd-`/`ctrl-`
  bindings. `Secondary+N` is Command+N on macOS and Ctrl+N on Linux/Windows.
- The native menu bar is built from the same action types as the toolbar and
  keybindings (`ui/actions.rs`), so a label or shortcut cannot drift.
- The keymap is fixed at startup in this English-only release. If locale or
  keymap switching is added, call `actions::install_menus` again after the
  keymap update so menu shortcut hints stay accurate.

## Platform-specific gaps

| Area | macOS | Windows |
|---|---|---|
| Window decorations | GPUI native decorations and traffic lights; minimum size set in `ui/mod.rs` | GPUI native title bar; minimum size set in `ui/mod.rs` |
| Activation | GPUI `ActivationPolicy::Regular` plus `cx.activate(true)` | default foreground activation |
| IPC | Unix socket; `sun_path` limited to 104 bytes, per-user `/tmp` fallback | blocked on the transport module; `Unsupported` until a named pipe lands |
| IPC socket path | `$XDG_RUNTIME_DIR/cdm.sock`, `$HOME/.local/share/cdm/ipc.sock`, `/tmp/cdm_<uid>.sock` | future path policy belongs in the transport module |
| Desktop opener | `open` | not implemented |
| Packaging | app bundle/signing is release work (`packaging/macos`) | MSI/winget is release work (`packaging/windows`) |

The single-instance invariant belongs to the daemon, not the GUI: multiple
client processes may connect to the same local endpoint, which keeps macOS
activation (`ActivationPolicy::Regular` + `cx.activate(true)`) and Windows
foreground behavior simple. Windows DPI scaling is GPUI-owned; do not add
manual scale factors in the UI.

A compile-only `cargo check` on macOS or Windows is not a port claim. The
native verification matrix remains in `docs/platform-port.md`.

## Verification

Run from `cdm-gui/`:

```sh
cargo fmt --check
cargo clippy --all-targets
cargo test
```

Then run one smoke session per Linux backend and confirm the window opens,
sidebar/tabs/search respond, and dialogs dismiss with Escape:

```sh
# Wayland
env -u DISPLAY WAYLAND_DISPLAY=wayland-1 target/debug/cdm-gui

# X11 (XWayland counts)
env -u WAYLAND_DISPLAY DISPLAY=:0 target/debug/cdm-gui
```

Check that no UI module regressed the platform boundary:

```sh
grep -RInE 'cfg\((target_os|unix|windows)' src/ui src/model.rs
```
