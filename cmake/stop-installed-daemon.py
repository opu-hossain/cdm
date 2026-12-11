#!/usr/bin/env python3
"""Stop Linux daemons started from the executable this install will replace."""

import argparse
import os
from pathlib import Path
import select
import signal
import sys


def is_daemon(process: Path, installed: Path) -> bool:
    try:
        executable = os.readlink(process / "exe")
        if executable not in (str(installed), f"{installed} (deleted)"):
            return False
        arguments = (process / "cmdline").read_bytes().split(b"\0")
        return len(arguments) == 3 and arguments[1] in (b"daemon", b"--daemon")
    except (FileNotFoundError, ProcessLookupError, PermissionError):
        # Exited processes, kernel threads, and processes hidden from this user.
        return False


def stop_daemon(process: Path, installed: Path) -> None:
    pid = int(process.name)
    try:
        fd = os.pidfd_open(pid)
    except ProcessLookupError:
        return
    try:
        # Recheck after opening the pidfd. Signals can never hit a reused PID.
        if not is_daemon(process, installed):
            return
        print(f"Stopping CDM daemon {pid} before replacing {installed}", flush=True)
        try:
            signal.pidfd_send_signal(fd, signal.SIGTERM)
        except ProcessLookupError:
            return
        waiter = select.poll()
        waiter.register(fd, select.POLLIN)
        if not waiter.poll(30_000):
            raise RuntimeError(f"CDM daemon {pid} did not exit within 30 seconds")
    finally:
        os.close(fd)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    args = parser.parse_args()
    installed = args.executable.parent.resolve() / args.executable.name
    try:
        for process in Path("/proc").iterdir():
            if process.name.isdecimal() and is_daemon(process, installed):
                stop_daemon(process, installed)
    except (AttributeError, OSError, RuntimeError) as error:
        print(f"CDM install: {error}. Stop the daemon before retrying.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
