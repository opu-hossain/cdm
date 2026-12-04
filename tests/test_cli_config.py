#!/usr/bin/env python3
"""Exercise daemon-owned settings through `cdm config` and IPC broadcasts."""

import json
import os
from pathlib import Path
import pty
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import time


def run(cdm, env, *args):
    return subprocess.run([cdm, *args], env=env, capture_output=True,
                          text=True, timeout=20)


def wait_for_socket(path, daemon):
    deadline = time.monotonic() + 10
    while not path.exists() and time.monotonic() < deadline:
        assert daemon.poll() is None, "daemon exited during startup"
        time.sleep(0.05)
    assert path.exists(), "daemon did not create the IPC socket"


def open_subscriber(socket_path):
    sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    sock.settimeout(5)
    sock.connect(str(socket_path))
    sock.sendall(struct.pack("=II", 0, 41))  # MSG_HELLO
    assert len(sock.recv(2)) == 2
    sock.sendall(struct.pack("=II", 0, 34))  # MSG_SUBSCRIBE_V2
    return sock


def read_event(sock):
    header = b""
    while len(header) < 8:
        chunk = sock.recv(8 - len(header))
        assert chunk, "daemon closed the subscriber socket"
        header += chunk
    length, message = struct.unpack("=II", header)
    payload = b""
    while len(payload) < length:
        chunk = sock.recv(length - len(payload))
        assert chunk, "daemon closed the subscriber socket"
        payload += chunk
    return message, payload


def main(cdm: str) -> None:
    with tempfile.TemporaryDirectory(prefix="cdm-cli-config-") as temporary:
        root = Path(temporary)
        runtime = root / "runtime"
        runtime.mkdir(mode=0o700)
        env = dict(os.environ, HOME=temporary, XDG_RUNTIME_DIR=str(runtime),
                   DOWNLOADMGR_ROOT=temporary, CDM_DISABLE_KEYRING="1")
        for name in ("XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME",
                     "XDG_STATE_HOME", "CDM_CONFIG_HOME", "CDM_DATA_HOME"):
            env.pop(name, None)
        master, slave = pty.openpty()
        daemon = subprocess.Popen([cdm, "daemon"], stdin=slave,
                                  stdout=subprocess.DEVNULL,
                                  stderr=subprocess.DEVNULL, env=env)
        os.close(slave)
        try:
            socket_path = runtime / "cdm.sock"
            wait_for_socket(socket_path, daemon)

            config_path = root / ".config/cdm/config.toml"
            path = run(cdm, env, "config", "path")
            assert path.returncode == 0, path
            assert path.stdout.strip() == str(config_path), path.stdout

            current = run(cdm, env, "config", "get",
                          "downloads.max_concurrent")
            assert current.returncode == 0, current
            assert current.stdout.strip() == "3", current.stdout

            subscriber = open_subscriber(socket_path)
            try:
                saved = run(cdm, env, "config", "set",
                            "downloads.max_concurrent", "6")
                assert saved.returncode == 0, saved
                assert "version" in saved.stdout, saved.stdout
                message, payload = read_event(subscriber)
                assert message == 71, message
                event = json.loads(payload)
                assert event["ok"] is True
                assert event["config"]["downloads"]["max_concurrent"] == 6
            finally:
                subscriber.close()

            updated = run(cdm, env, "config", "get",
                          "downloads.max_concurrent")
            assert updated.stdout.strip() == "6", updated.stdout
            assert config_path.exists()
            assert config_path.stat().st_mode & 0o777 == 0o600
            text = config_path.read_text()
            assert "max_concurrent = 6" in text
            assert "default_directory = " in text

            assert run(cdm, env, "config", "set",
                       "proxy.url", "http://127.0.0.1:3128",
                       "proxy.mode", "1").returncode == 0
            stored = run(cdm, env, "config", "get", "proxy.has_password")
            assert stored.stdout.strip() == "false", stored.stdout
            assert run(cdm, env, "config", "set", "proxy.password",
                       "s3cret").returncode == 0
            assert run(cdm, env, "config", "set", "security.scanner_args",
                       "--scan").returncode == 0
            stored = run(cdm, env, "config", "get", "proxy.has_password")
            assert stored.stdout.strip() == "true", stored.stdout
            redacted = run(cdm, env, "config", "get", "proxy.password")
            assert redacted.returncode != 0, redacted.stdout
            everything = run(cdm, env, "config", "get")
            assert everything.returncode == 0, everything.stderr
            assert "s3cret" not in everything.stdout
            assert "s3cret" in config_path.read_text()

            settings_file = root / "cdm-settings.json"
            exported = run(cdm, env, "config", "export", str(settings_file))
            assert exported.returncode == 0, exported.stderr
            document = json.loads(settings_file.read_text())
            assert document["version"] == 1
            assert "downloads" not in document
            assert document["settings"]["downloads"]["max_concurrent"] == 6
            assert "password" not in document["settings"]["proxy"]
            assert document["settings"]["proxy"]["has_password"] is True
            assert "scanner_args" not in document["settings"]["security"]
            assert settings_file.stat().st_mode & 0o777 == 0o600
            assert "s3cret" not in settings_file.read_text()
            assert "--scan" not in settings_file.read_text()

            assert run(cdm, env, "config", "set",
                       "downloads.max_concurrent", "4").returncode == 0
            imported = run(cdm, env, "config", "import", str(settings_file))
            assert imported.returncode == 0, imported.stderr
            restored = run(cdm, env, "config", "get",
                           "downloads.max_concurrent")
            assert restored.stdout.strip() == "6", restored.stdout
            assert run(cdm, env, "config", "get",
                       "proxy.has_password").stdout.strip() == "true"
            assert run(cdm, env, "config", "get",
                       "security.scanner_args").stdout.strip() == "--scan"

            invalid_file = root / "invalid-settings.json"
            invalid_file.write_text(json.dumps({
                "version": 1,
                "settings": {"downloads": {"max_concurrent": 999}},
            }))
            rejected = run(cdm, env, "config", "import", str(invalid_file))
            assert rejected.returncode != 0, rejected.stdout
            assert run(cdm, env, "config", "get",
                       "downloads.max_concurrent").stdout.strip() == "6"

            unknown_file = root / "unknown-settings.json"
            unknown_file.write_text(json.dumps({
                "version": 1,
                "settings": {"downloads": {"not_a_setting": 1}},
            }))
            unknown = run(cdm, env, "config", "import", str(unknown_file))
            assert unknown.returncode != 0, unknown.stdout

            unknown = run(cdm, env, "config", "get", "downloads.nope")
            assert unknown.returncode != 0
            invalid = run(cdm, env, "config", "set",
                          "downloads.max_concurrent", "999")
            assert invalid.returncode != 0
            checked = run(cdm, env, "config", "check")
            assert checked.returncode == 0, checked.stderr
            assert "valid" in checked.stdout.lower()
        finally:
            daemon.send_signal(signal.SIGTERM)
            daemon.wait(timeout=5)
            os.close(master)


if __name__ == "__main__":
    main(sys.argv[1])
