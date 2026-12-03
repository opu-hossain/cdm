#!/usr/bin/env python3
"""Verify portable markers and CDM/XDG path overrides reach the daemon."""

import os
import pty
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def clean_env(root: Path) -> dict:
    env = dict(os.environ, HOME=str(root / "home"))
    for name in (
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_CACHE_HOME",
        "XDG_STATE_HOME",
        "XDG_RUNTIME_DIR",
        "CDM_CONFIG_HOME",
        "CDM_DATA_HOME",
        "CDM_CACHE_HOME",
        "CDM_STATE_HOME",
        "CDM_RUNTIME_DIR",
    ):
        env.pop(name, None)
    return env


def run(cdm: Path, env: dict, *args: str) -> subprocess.CompletedProcess:
    return subprocess.run([str(cdm), *args], env=env, capture_output=True,
                          text=True, timeout=20)


def wait_for_socket(path: Path, daemon: subprocess.Popen) -> None:
    deadline = time.monotonic() + 10
    while not path.exists() and time.monotonic() < deadline:
        assert daemon.poll() is None, "daemon exited during startup"
        time.sleep(0.05)
    assert path.exists(), f"daemon did not create {path}"


def main(binary: str) -> None:
    source = Path(binary).resolve()
    with tempfile.TemporaryDirectory(prefix="cdm-paths-portable-") as temporary:
        root = Path(temporary)
        (root / "home").mkdir()
        bindir = root / "app"
        bindir.mkdir()
        cdm = bindir / "cdm"
        shutil.copy2(source, cdm)
        (bindir / "cdm.portable").write_text("")
        env = clean_env(root)
        env["DOWNLOADMGR_ROOT"] = str(root)

        config_path = run(cdm, env, "config", "path")
        assert config_path.returncode == 0, config_path
        assert config_path.stdout.strip() == str(
            bindir / "cdm-portable" / "config" / "config.toml"
        ), config_path.stdout

        override = root / "override-config"
        env["CDM_CONFIG_HOME"] = str(override)
        config_path = run(cdm, env, "config", "path")
        assert config_path.returncode == 0, config_path
        assert config_path.stdout.strip() == str(override / "config.toml")

        # The daemon must use the portable data directory as well as config.
        env.pop("CDM_CONFIG_HOME")
        runtime = root / "runtime"
        runtime.mkdir(mode=0o700)
        env["XDG_RUNTIME_DIR"] = str(runtime)
        master, slave = pty.openpty()
        daemon = subprocess.Popen(
            [str(cdm), "daemon"],
            stdin=slave,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            env=env,
        )
        os.close(slave)
        try:
            wait_for_socket(runtime / "cdm.sock", daemon)
            portable_data = bindir / "cdm-portable" / "data"
            portable_state = bindir / "cdm-portable" / "state"
            assert (portable_data / "downloads.db").exists()
            assert (portable_state / "daemon.log").exists()
            assert not (portable_data / "daemon.log").exists()
            assert not (root / "home" / ".local" / "share" / "cdm").exists()
            assert not (root / "home" / ".local" / "state" / "cdm").exists()
        finally:
            daemon.send_signal(signal.SIGTERM)
            daemon.wait(timeout=5)
            os.close(master)

        # CDM_DATA_HOME, CDM_STATE_HOME, and CDM_RUNTIME_DIR override the
        # portable defaults.
        data_override = root / "override-data"
        state_override = root / "override-state"
        runtime_override = root / "override-runtime"
        runtime_override.mkdir(mode=0o700)
        env["CDM_DATA_HOME"] = str(data_override)
        env["CDM_STATE_HOME"] = str(state_override)
        env["CDM_RUNTIME_DIR"] = str(runtime_override)
        master, slave = pty.openpty()
        daemon = subprocess.Popen(
            [str(cdm), "daemon"],
            stdin=slave,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            env=env,
        )
        os.close(slave)
        try:
            wait_for_socket(runtime_override / "cdm.sock", daemon)
            assert (data_override / "downloads.db").exists()
            assert (state_override / "daemon.log").exists()
        finally:
            daemon.send_signal(signal.SIGTERM)
            daemon.wait(timeout=5)
            os.close(master)


if __name__ == "__main__":
    main(sys.argv[1])
