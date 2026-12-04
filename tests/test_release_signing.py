#!/usr/bin/env python3
"""Release tags must be annotated and, when required, signed."""

from __future__ import annotations

import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
VERIFY = ROOT / "scripts" / "verify-release-tag.py"


def run(repo: pathlib.Path, *args: str, env: dict[str, str] | None = None):
    return subprocess.run(
        [sys.executable, "-B", str(VERIFY), "--repo", str(repo), *args],
        text=True,
        capture_output=True,
        env=env,
        check=False,
    )


def git(repo: pathlib.Path, *args: str, env: dict[str, str] | None = None):
    return subprocess.run(
        ["git", "-C", str(repo), *args],
        text=True,
        capture_output=True,
        env=env,
        check=True,
    )


def main() -> None:
    if not shutil.which("ssh-keygen"):
        print("skipping release tag signing: ssh-keygen is not available")
        return

    with tempfile.TemporaryDirectory(prefix="cdm-tag-verify-") as temp:
        directory = pathlib.Path(temp)
        repo = directory / "repo"
        repo.mkdir()
        home = directory / "home"
        home.mkdir()
        env = os.environ.copy()
        env["HOME"] = str(home)
        env["GIT_CONFIG_NOSYSTEM"] = "1"

        git(repo, "init", "-q", "-b", "main", env=env)
        git(repo, "config", "user.name", "cdm test", env=env)
        git(repo, "config", "user.email", "test@example.invalid", env=env)
        (repo / "README").write_text("release\n", encoding="utf-8")
        git(repo, "add", "README", env=env)
        git(repo, "commit", "-q", "-m", "initial", env=env)

        key = directory / "release_key"
        subprocess.run(
            ["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C",
             "release@example.invalid", "-f", str(key)],
            check=True,
            env=env,
        )
        allowed = directory / "allowed_signers"
        allowed.write_text(
            f"release@example.invalid {key.with_suffix('.pub').read_text(encoding='utf-8').strip()}\n",
            encoding="utf-8",
        )
        git(repo, "config", "gpg.format", "ssh", env=env)
        git(repo, "config", "user.signingkey", str(key), env=env)
        git(repo, "config", "gpg.ssh.allowedSignersFile", str(allowed), env=env)

        git(repo, "tag", "-s", "v0.4.0", "-m", "Release v0.4.0", env=env)
        result = run(repo, "v0.4.0", "--require-signed", env=env)
        assert result.returncode == 0, result.stdout + result.stderr
        assert "signature is valid" in result.stdout

        git(repo, "tag", "-a", "v0.4.1", "-m", "Release v0.4.1", env=env)
        result = run(repo, "v0.4.1", "--require-signed", env=env)
        assert result.returncode != 0
        assert "not signed" in result.stderr
        result = run(repo, "v0.4.1", "--allow-unsigned", env=env)
        assert result.returncode == 0, result.stdout + result.stderr
        assert "unsigned" in result.stdout

        git(repo, "tag", "v0.4.2", env=env)
        result = run(repo, "v0.4.2", "--allow-unsigned", env=env)
        assert result.returncode != 0
        assert "lightweight" in result.stderr

        result = run(repo, "v9.9.9", "--allow-unsigned", env=env)
        assert result.returncode != 0
        assert "does not exist" in result.stderr

    print("release tag verification is enforced")


if __name__ == "__main__":
    main()
