#!/usr/bin/env python3
"""Exercise the opt-in systemd user-unit autostart adapter."""

import os
import subprocess
import sys
import tempfile
from pathlib import Path


def main() -> None:
    binary = str(Path(sys.argv[1]).resolve())
    with tempfile.TemporaryDirectory(prefix="cdm-systemd-autostart-") as temporary:
        root = Path(temporary)
        home = root / "home"
        runtime = root / "runtime"
        home.mkdir()
        runtime.mkdir(mode=0o700)
        env = dict(os.environ, HOME=str(home), XDG_RUNTIME_DIR=str(runtime),
                   CDM_AUTOSTART_BACKEND="systemd")
        for name in ("XDG_CONFIG_HOME", "XDG_CONFIG_DIRS", "CDM_CONFIG_HOME",
                     "CDM_DATA_HOME"):
            env.pop(name, None)

        def command(*actions: str) -> subprocess.CompletedProcess:
            return subprocess.run([binary, "daemon", *actions], env=env,
                                  text=True, capture_output=True, timeout=20)

        unit = home / ".config" / "systemd" / "user" / "cdm-daemon.service"
        wants = (home / ".config" / "systemd" / "user" / "default.target.wants"
                 / "cdm-daemon.service")

        enabled = command("enable")
        assert enabled.returncode == 0, enabled
        assert f"Autostart: enabled (wrote {unit})" in enabled.stdout, enabled.stdout
        assert unit.exists()
        assert wants.is_symlink()
        assert wants.resolve() == unit.resolve()
        text = unit.read_text()
        assert "Environment=CDM_FOREGROUND=1" in text
        assert f"ExecStart={binary} daemon" in text

        status = command("status")
        assert status.returncode == 0, status
        assert "Autostart: enabled\n" in status.stdout, status.stdout
        assert f"Entry: {unit}\n" in status.stdout, status.stdout
        assert status.stdout.endswith("Daemon: not running\n"), status.stdout

        disabled = command("disable")
        assert disabled.returncode == 0, disabled
        assert "Autostart: disabled" in disabled.stdout, disabled.stdout
        assert not wants.exists()
        assert not unit.exists()

        status = command("status")
        assert status.returncode == 0, status
        assert "Autostart: disabled\n" in status.stdout, status.stdout
        assert "Entry: (none)\n" in status.stdout, status.stdout

        # CDM_CONFIG_HOME moves the unit with the rest of the config.
        custom = root / "custom-config"
        env["CDM_CONFIG_HOME"] = str(custom)
        custom_unit = custom / "systemd" / "user" / "cdm-daemon.service"
        custom_wants = (custom / "systemd" / "user" / "default.target.wants"
                        / "cdm-daemon.service")
        enabled = command("enable")
        assert enabled.returncode == 0, enabled
        assert custom_unit.exists()
        assert custom_wants.is_symlink()
        assert command("disable").returncode == 0
        assert not custom_wants.exists()
        assert not custom_unit.exists()


if __name__ == "__main__":
    main()
