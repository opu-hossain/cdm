#!/usr/bin/env python3
"""Exercise the install hook with real, isolated CDM daemons and prefixes."""

import os
from pathlib import Path
import pty
import subprocess
import sys
import tempfile
import time


def main() -> None:
    cmake, binary = sys.argv[1:]
    helpers = Path(__file__).resolve().parents[1] / "cmake"
    with tempfile.TemporaryDirectory(prefix="cdm-install-upgrade-") as directory:
        root = Path(directory)
        prefix = root / "prefix with spaces"
        other = root / "other"
        stage = root / "stage"
        build = root / "build"
        (root / "CMakeLists.txt").write_text(
            "cmake_minimum_required(VERSION 3.20)\n"
            "project(install_fixture NONE)\n"
            'set(CMAKE_INSTALL_BINDIR bin)\n'
            f'set(Python3_EXECUTABLE "{sys.executable}")\n'
            f'set(CDM_STOP_DAEMON_SCRIPT "{helpers / "stop-installed-daemon.py"}")\n'
            f'configure_file("{helpers / "StopInstalledDaemon.cmake.in"}" stop.cmake @ONLY)\n'
            'install(SCRIPT "${CMAKE_CURRENT_BINARY_DIR}/stop.cmake")\n'
            f'install(PROGRAMS "{binary}" DESTINATION bin RENAME cdm)\n'
        )
        env = os.environ.copy()
        env.pop("DESTDIR", None)
        subprocess.run([cmake, "-S", str(root), "-B", str(build)], check=True, env=env)

        def install(path, staging=None):
            return subprocess.check_output(
                [cmake, "--install", str(build), "--prefix", str(path)],
                text=True, env=env if staging is None else dict(env, DESTDIR=str(staging)),
                timeout=40,
            )

        processes = []
        masters = []

        def start(path, name):
            home = root / f"{name}-home"
            runtime = root / f"{name}-run"
            home.mkdir()
            runtime.mkdir(mode=0o700)
            xdg = {key: str(home / key.lower()) for key in (
                "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME",
            )}
            process_env = dict(env, **xdg, HOME=str(home), XDG_RUNTIME_DIR=str(runtime),
                               CDM_RUNTIME_DIR=str(runtime), DOWNLOADMGR_ROOT=str(home))
            master, slave = pty.openpty()
            masters.append(master)
            with os.fdopen(slave, "rb") as stdin:
                process = subprocess.Popen(
                    [str(path / "bin/cdm"), "daemon"], stdin=stdin,
                    stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=process_env,
                )
            processes.append(process)
            deadline = time.monotonic() + 5
            while not (runtime / "cdm.sock").exists():
                assert process.poll() is None and time.monotonic() < deadline
                time.sleep(0.05)
            return process

        try:
            assert "Stopping CDM daemon" not in install(prefix)
            install(other)
            installed = start(prefix, "installed")
            unrelated = start(other, "other")
            assert "Stopping CDM daemon" not in install(prefix, stage)
            assert installed.poll() is None
            assert (stage / prefix.relative_to("/") / "bin/cdm").is_file()

            assert f"Stopping CDM daemon {installed.pid}" in install(prefix)
            assert installed.wait(timeout=5) == 0

            # Replacing a binary can leave a live process on a deleted inode.
            stale = start(prefix, "stale")
            executable = prefix / "bin/cdm"
            executable.unlink()
            assert f"Stopping CDM daemon {stale.pid}" in install(prefix)
            assert stale.wait(timeout=5) == 0
            assert unrelated.poll() is None
            assert executable.read_bytes() == Path(binary).read_bytes()
        finally:
            for process in processes:
                if process.poll() is None:
                    process.terminate()
                process.wait(timeout=10)
            for master in masters:
                os.close(master)


if __name__ == "__main__":
    main()
