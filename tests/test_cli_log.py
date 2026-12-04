#!/usr/bin/env python3
"""Verify local log discovery and tailing work without a daemon."""

import os
from pathlib import Path
import select
import subprocess
import sys
import tempfile


def run(cdm: Path, env: dict, *args: str) -> subprocess.CompletedProcess:
    return subprocess.run([str(cdm), *args], env=env, capture_output=True,
                          text=True, timeout=10)


def main(binary: str) -> None:
    with tempfile.TemporaryDirectory(prefix="cdm-log-cli-") as temporary:
        root = Path(temporary)
        home = root / "home"
        state = root / "state"
        runtime = root / "runtime"
        home.mkdir()
        state.mkdir()
        runtime.mkdir(mode=0o700)
        lines = [f"line {i:03d}" for i in range(1, 61)]
        (state / "daemon.log").write_text("\n".join(lines) + "\n")

        env = dict(os.environ, HOME=str(home),
                   XDG_RUNTIME_DIR=str(runtime),
                   DOWNLOADMGR_ROOT=str(root),
                   CDM_STATE_HOME=str(state))
        for key in ("XDG_STATE_HOME", "CDM_LOG_FILE"):
            env.pop(key, None)

        result = run(binary, env, "log", "path")
        assert result.returncode == 0, result
        assert f"daemon\t{state / 'daemon.log'}\tpresent" in result.stdout, result.stdout
        assert "cli\t(stderr)\t-" in result.stdout, result.stdout

        cli_result = run(binary, env, "cli", "log", "path")
        assert cli_result.returncode == 0, cli_result
        assert cli_result.stdout == result.stdout, cli_result.stdout

        tail = run(binary, env, "log", "tail", "-n", "5")
        assert tail.returncode == 0, tail
        assert tail.stdout.splitlines() == lines[-5:], tail.stdout

        default_tail = run(binary, env, "log", "tail")
        assert default_tail.returncode == 0, default_tail
        assert default_tail.stdout.splitlines() == lines[-50:]

        follow = subprocess.Popen(
            [str(binary), "log", "tail", "-n", "1", "-f"],
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        try:
            assert follow.stdout.readline().rstrip("\n") == lines[-1]
            with (state / "daemon.log").open("a") as handle:
                handle.write("line 061\n")
            ready, _, _ = select.select([follow.stdout], [], [], 5)
            assert ready, "follow did not emit the appended line"
            assert follow.stdout.readline().rstrip("\n") == "line 061"
        finally:
            follow.terminate()
            follow.wait(timeout=5)

        invalid = run(binary, env, "log", "tail", "-n", "0")
        assert invalid.returncode != 0, invalid
        assert invalid.stderr, invalid

        doctor = run(binary, env, "doctor")
        assert doctor.returncode == 0, doctor
        assert f"state        {state} (present)" in doctor.stdout, doctor.stdout
        assert f"socket       {runtime / 'cdm.sock'} (missing)" in doctor.stdout, doctor.stdout
        assert "daemon: not running" in doctor.stdout
        assert "config: missing (defaults apply)" in doctor.stdout
        assert "native log sink:" in doctor.stdout
        assert "recent daemon log (last 100 lines):" in doctor.stdout
        assert "line 060" in doctor.stdout, doctor.stdout
        assert f"daemon\t{state / 'daemon.log'}\tpresent" in doctor.stdout

        (state / "daemon.log").unlink()
        missing = run(binary, env, "log", "tail", "-n", "5")
        assert missing.returncode != 0, missing
        assert "no log file" in missing.stderr, missing.stderr


if __name__ == "__main__":
    main(sys.argv[1])
