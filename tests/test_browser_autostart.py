#!/usr/bin/env python3
"""Verify a browser offer starts the daemon after a fresh login."""

import json
import os
from pathlib import Path
import re
import signal
import struct
import subprocess
import sys
import tempfile
import time

from test_browser_end_to_end import native_reply


def main(native_host: str) -> None:
    with tempfile.TemporaryDirectory(prefix="cdm-browser-autostart-") as root:
        runtime = Path(root) / "runtime"
        runtime.mkdir(mode=0o700)
        header = Path(__file__).resolve().parents[1] / "src/platform/ipc_protocol.h"
        protocol = re.search(r"^#define IPC_PROTOCOL_VERSION (\d+)$",
                             header.read_text(), re.MULTILINE).group(1)
        gui = Path(root) / "cdm-gui"
        gui.write_text(f'''#!{sys.executable}
import os
from pathlib import Path
import sys

if sys.argv[1:] == ["--ipc-version"]:
    print({protocol})
else:
    assert len(sys.argv) == 3 and sys.argv[1] == "--offer"
    with (Path.home() / "popup-offers").open("a") as log:
        print(int(sys.argv[2]), file=log)
    os.write(int(os.environ["CDM_BROWSER_READY_FD"]), b"R")
''')
        gui.chmod(0o755)
        environment = os.environ.copy()
        environment.update({
            "HOME": root,
            "XDG_RUNTIME_DIR": str(runtime),
            "DOWNLOADMGR_ROOT": root,
            "CDM_GUI_BINARY": str(gui),
        })
        host = subprocess.Popen([native_host], stdin=subprocess.PIPE,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                env=environment)
        daemon_pid = None
        try:
            offer_ids = []
            for request_id in ("autostart-test-1", "autostart-test-2"):
                payload = json.dumps({
                    "type": "download_offer", "request_id": request_id,
                    "url": f"https://example.org/{request_id}.bin", "filename": "file.bin",
                }).encode()
                host.stdin.write(struct.pack("=I", len(payload)) + payload)
                host.stdin.flush()
                reply = native_reply(host, time.monotonic() + 10)
                assert reply["type"] == "offer_registered", reply
                assert reply["request_id"] == request_id, reply
                offer_ids.append(str(reply["offer_id"]))
            offers_log = Path(root) / "popup-offers"
            deadline = time.monotonic() + 5
            launched = []
            while time.monotonic() < deadline:
                if offers_log.exists():
                    launched = offers_log.read_text().splitlines()
                    if len(launched) >= len(offer_ids):
                        break
                time.sleep(0.05)
            assert launched == offer_ids, launched
            assert (runtime / "cdm.sock").exists()
            log = Path(root) / ".local/state/cdm/daemon.log"
            startup_lines = [line for line in log.read_text().splitlines()
                             if "Daemon started, listening" in line]
            assert len(startup_lines) == 1, startup_lines
            match = re.search(r"pid=(\d+)", startup_lines[0])
            if match:
                daemon_pid = int(match.group(1))
            assert daemon_pid, "could not locate isolated daemon PID"
            status = subprocess.run(
                [str(Path(native_host).with_name("cdm")), "daemon", "status"],
                env=environment, text=True, capture_output=True, check=True,
            )
            assert status.stdout.endswith(f"Daemon: running (pid {daemon_pid})\n")
            assert not status.stderr, status.stderr
            print(f"two browser offers: one daemon startup, pid={daemon_pid}; status agrees")
        finally:
            host.stdin.close()
            try:
                host.wait(timeout=3)
            except subprocess.TimeoutExpired:
                host.kill()
                host.wait(timeout=3)
            if daemon_pid:
                os.kill(daemon_pid, signal.SIGTERM)
                deadline = time.monotonic() + 5
                while (runtime / "cdm.sock").exists() and time.monotonic() < deadline:
                    time.sleep(0.05)


if __name__ == "__main__":
    main(sys.argv[1])
