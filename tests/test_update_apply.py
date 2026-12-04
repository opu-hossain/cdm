#!/usr/bin/env python3
"""Exercise verified download, apply, and rollback against a loopback feed."""

from __future__ import annotations

import hashlib
import http.server
import io
import json
import os
from pathlib import Path
import stat
import subprocess
import sys
import tarfile
import tempfile
import threading


class Feed:
    def __init__(self) -> None:
        self.version = "99.0.0"
        self.asset = self.make_asset("99.0.0")
        self.tampered = False
        self.asset_requests = 0

    @staticmethod
    def make_asset(version: str) -> bytes:
        buffer = io.BytesIO()
        with tarfile.open(fileobj=buffer, mode="w:gz") as archive:
            for name, data, mode in (
                (f"cdm-{version}/bin/cdm", b"#!/bin/sh\necho new\n", 0o755),
                (f"cdm-{version}/bin/cdm-gui", b"gui\n", 0o755),
                (f"cdm-{version}/share/cdm/readme", b"notes\n", 0o644),
            ):
                info = tarfile.TarInfo(name)
                info.size = len(data)
                info.mode = mode
                archive.addfile(info, io.BytesIO(data))
        return buffer.getvalue()

    def manifest(self, port: int) -> bytes:
        digest = hashlib.sha256(self.asset).hexdigest()
        return json.dumps(
            {
                "schema": 1,
                "channel": "stable",
                "version": self.version,
                "tag": f"v{self.version}",
                "released_at": "2026-12-03T12:00:00Z",
                "min_supported": "0.0.1",
                "rollout": 100,
                "notes_url": "https://example.test/releases/latest",
                "assets": [
                    {
                        "os": "linux",
                        "arch": "x86_64",
                        "format": "tarball",
                        "url": f"http://127.0.0.1:{port}/"
                        f"cdm-{self.version}-linux-x86_64.tar.gz",
                        "size": len(self.asset),
                        "sha256": digest,
                    }
                ],
            }
        ).encode()


def make_server(feed: Feed):
    class Handler(http.server.BaseHTTPRequestHandler):
        def log_message(self, *args) -> None:  # noqa: ANN002
            pass

        def do_GET(self) -> None:  # noqa: N802
            if self.path == "/update-stable.json":
                body = feed.manifest(self.server.server_address[1])
                self.send_response(200)
                self.send_header("Content-Length", str(len(body)))
                self.send_header("ETag", f'"{feed.version}"')
                self.end_headers()
                self.wfile.write(body)
                return
            if self.path.endswith(".tar.gz"):
                feed.asset_requests += 1
                body = feed.asset
                if feed.tampered:
                    body = body[:-1] + bytes([body[-1] ^ 0xFF])
                self.send_response(200)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
                return
            self.send_error(404)

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def run(cdm: str, env: dict[str, str], *args: str) -> subprocess.CompletedProcess:
    return subprocess.run(
        [cdm, *args], env=env, capture_output=True, text=True, timeout=60
    )


def write_config(path: Path, port: int, mode: str = "notify") -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        "config_version = 3\n"
        "[update]\n"
        f'mode = "{mode}"\n'
        'channel = "stable"\n'
        "check_interval_hours = 24\n"
        f'base_url = "http://127.0.0.1:{port}/update-stable.json"\n'
        'pinned_version = ""\n'
    )


def make_install(prefix: Path) -> None:
    binary = prefix / "versions/0.3.1/bin/cdm"
    binary.parent.mkdir(parents=True)
    binary.write_text("old binary\n")
    binary.chmod(0o755)
    (prefix / "current").symlink_to("versions/0.3.1")


def current_version(prefix: Path) -> str:
    target = os.readlink(prefix / "current")
    return Path(target).name


def main(cdm: str) -> None:
    with tempfile.TemporaryDirectory(prefix="cdm-update-apply-") as temporary:
        root = Path(temporary)
        state_home = root / "state"
        prefix = root / "prefix"
        make_install(prefix)

        marker = root / "install-source"
        marker.write_text("portable\n")

        runtime_home = root / "runtime"
        runtime_home.mkdir()
        env = dict(
            os.environ,
            HOME=temporary,
            XDG_RUNTIME_DIR=str(runtime_home),
            XDG_STATE_HOME=str(state_home),
            DOWNLOADMGR_ROOT=temporary,
            CDM_INSTALL_SOURCE_FILE=str(marker),
            CDM_UPDATE_INSTALL_ROOT=str(prefix),
        )
        for key in ("XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME",
                    "CDM_UPDATE_FAILPOINT"):
            env.pop(key, None)

        feed = Feed()
        server = make_server(feed)
        port = server.server_address[1]
        config = root / ".config/cdm/config.toml"
        write_config(config, port)
        try:
            checked = run(cdm, env, "update", "check", "--force")
            assert checked.returncode == 0, checked
            assert feed.version in checked.stdout, checked.stdout

            downloaded = run(cdm, env, "update", "download")
            assert downloaded.returncode == 0, downloaded
            assert "verified" in downloaded.stdout.lower(), downloaded.stdout
            assert feed.asset_requests == 1, feed.asset_requests
            update_dir = state_home / "cdm" / "updates" / feed.version
            assets = list(update_dir.iterdir())
            assert len(assets) == 1, assets
            assert stat.S_IMODE(assets[0].stat().st_mode) == 0o600
            assert assets[0].read_bytes() == feed.asset

            applied = run(cdm, env, "update", "apply")
            assert applied.returncode == 0, applied
            assert "Installed cdm 99.0.0" in applied.stdout, applied.stdout
            assert current_version(prefix) == "99.0.0"
            assert (prefix / "versions/0.3.1/bin/cdm").exists()
            installed = prefix / "versions/99.0.0/bin/cdm"
            assert installed.exists() and os.access(installed, os.X_OK)

            rolled = run(cdm, env, "update", "rollback")
            assert rolled.returncode == 0, rolled
            assert current_version(prefix) == "0.3.1"
            assert "0.3.1" in rolled.stdout, rolled.stdout

            # A tampered asset is rejected and the active version is unchanged.
            feed.version = "99.0.1"
            feed.asset = Feed.make_asset("99.0.1")
            feed.tampered = True
            checked = run(cdm, env, "update", "check", "--force")
            assert checked.returncode == 0, checked
            bad = run(cdm, env, "update", "download")
            assert bad.returncode == 1, bad
            assert "verification failed" in bad.stderr.lower(), bad.stderr
            assert current_version(prefix) == "0.3.1"
            assert not list(update_dir.glob("*.part.*"))

            # A package-managed install refuses and prints the manager command.
            marker.write_text("deb\n")
            refused = run(cdm, env, "update", "apply")
            assert refused.returncode == 1, refused
            assert "apt" in refused.stderr, refused.stderr
            assert current_version(prefix) == "0.3.1"

            # update.mode = "off" makes no network request.
            marker.write_text("portable\n")
            write_config(config, port, mode="off")
            requests = feed.asset_requests
            disabled = run(cdm, env, "update", "download")
            assert disabled.returncode == 1, disabled
            assert "disabled" in disabled.stderr.lower(), disabled.stderr
            assert feed.asset_requests == requests

            # The detached helper waits for the old process, then execs the new
            # binary as `cdm daemon`.
            helper_out = root / "helper-args"
            fake = root / "fake-cdm"
            fake.write_text(f"#!/bin/sh\necho $@ > {helper_out}\n")
            fake.chmod(0o755)
            sleeper = subprocess.Popen(["sleep", "30"])
            helper = subprocess.Popen(
                [
                    cdm,
                    "update-helper",
                    "--wait-pid",
                    str(sleeper.pid),
                    "--exec",
                    str(fake),
                ],
                env=env,
            )
            sleeper.terminate()
            sleeper.wait(timeout=10)
            helper.wait(timeout=10)
            assert helper.returncode == 0, helper.returncode
            assert helper_out.read_text().strip() == "daemon"
        finally:
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: test_update_apply.py CDM_BINARY")
    main(sys.argv[1])
