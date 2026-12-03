#!/usr/bin/env python3
"""Daemon logs must not contain signed URLs, cookies, auth headers, or secrets."""

import os
from pathlib import Path
import pty
import signal
import subprocess
import sys
import tempfile
import time

SENTINELS = (
    "synthetic-signed-secret",
    "synthetic-cookie-secret",
    "synthetic-auth-secret",
    "synthetic-proxy-secret",
    "synthetic-scanner-secret",
    "synthetic-token",
    "X-Amz-Signature",
    "user:pass",
)


def main(cdm: str) -> None:
    with tempfile.TemporaryDirectory(prefix="cdm-log-secrets-") as temporary:
        root = Path(temporary)
        home = root / "home"
        home.mkdir()
        downloads = home / "Downloads"
        downloads.mkdir()
        runtime = root / "runtime"
        runtime.mkdir(mode=0o700)
        config_dir = home / ".config" / "cdm"
        config_dir.mkdir(parents=True)
        (config_dir / "config.toml").write_text(
            f'[downloads]\n'
            f'default_directory = "{downloads}"\n'
            f'[security]\n'
            f'scanner_command = "/bin/true"\n'
            f'scanner_args = "synthetic-scanner-secret"\n'
            f'[proxy]\n'
            f'mode = 1\n'
            f'url = "http://127.0.0.1:1"\n'
            f'password = "synthetic-proxy-secret"\n'
            f'[log]\n'
            f'level = "debug"\n'
        )

        env = dict(
            os.environ,
            HOME=str(home),
            XDG_CONFIG_HOME=str(home / ".config"),
            XDG_DATA_HOME=str(home / ".local" / "share"),
            XDG_STATE_HOME=str(home / ".local" / "state"),
            XDG_RUNTIME_DIR=str(runtime),
            DOWNLOADMGR_ROOT=str(root),
            CDM_DISABLE_KEYRING="1",
        )
        for key in (
            "CDM_CONFIG_HOME",
            "CDM_DATA_HOME",
            "CDM_STATE_HOME",
            "CDM_LOG_FILE",
            "CDM_LOG_LEVEL",
            "CDM_LOG",
            "CDM_PROXY_PASSWORD",
        ):
            env.pop(key, None)

        master, slave = pty.openpty()
        daemon = subprocess.Popen(
            [cdm, "daemon"],
            stdin=slave,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            env=env,
        )
        os.close(slave)
        try:
            socket_path = runtime / "cdm.sock"
            deadline = time.monotonic() + 10
            while not socket_path.exists() and time.monotonic() < deadline:
                assert daemon.poll() is None, "daemon exited during startup"
                time.sleep(0.05)
            assert socket_path.exists(), "daemon did not create its socket"

            url = (
                "http://user:pass@127.0.0.1:1/file.bin"
                "?X-Amz-Signature=synthetic-signed-secret"
                "&token=synthetic-token"
            )
            added = subprocess.run(
                [
                    cdm,
                    "cli",
                    "add",
                    url,
                    str(downloads),
                    "--cookie",
                    "synthetic-cookie-secret",
                    "--header",
                    "Authorization: Bearer synthetic-auth-secret",
                ],
                env=env,
                capture_output=True,
                text=True,
                timeout=10,
            )
            assert added.returncode == 0, added

            log_path = home / ".local" / "state" / "cdm" / "daemon.log"
            deadline = time.monotonic() + 10
            text = ""
            while time.monotonic() < deadline:
                if log_path.exists():
                    text = log_path.read_text(errors="replace")
                    if ("127.0.0.1:1/file.bin" in text and
                            "[download=" in text):
                        break
                time.sleep(0.1)
            assert log_path.exists(), "daemon log was not created"
            assert text, "daemon log is empty"
            for sentinel in SENTINELS:
                assert sentinel not in text, f"leaked {sentinel!r}:\n{text}"
            assert "127.0.0.1:1/file.bin" in text, "the redacted URL was not logged"
            assert "[download=" in text, "download context is missing"
        finally:
            daemon.send_signal(signal.SIGTERM)
            try:
                daemon.wait(timeout=5)
            except subprocess.TimeoutExpired:
                daemon.kill()
                daemon.wait(timeout=5)
            os.close(master)


if __name__ == "__main__":
    main(sys.argv[1])
