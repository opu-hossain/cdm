#!/usr/bin/env python3
"""install.sh must verify the published checksum before installing anything."""

from __future__ import annotations

import hashlib
import os
import pathlib
import subprocess
import sys
import tarfile
import tempfile


ROOT = pathlib.Path(__file__).resolve().parents[1]
INSTALLER = ROOT / "install.sh"
VERSION = "9.9.9-rc1"
ARCH = "x86_64"


def make_release(directory: pathlib.Path) -> None:
    source = directory / "source" / f"cdm-{VERSION}"
    (source / "bin").mkdir(parents=True)
    (source / "share" / "cdm").mkdir(parents=True)
    (source / "share" / "applications").mkdir(parents=True)
    for name in ("cdm", "cdm-gui", "cdm_native_host"):
        script = source / "bin" / name
        script.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
        script.chmod(0o755)
    (source / "share" / "cdm" / "install-source").write_text(
        "portable\n", encoding="utf-8"
    )
    (source / "share" / "applications" / "cdm.desktop").write_text(
        "[Desktop Entry]\n", encoding="utf-8"
    )

    release = directory / "release"
    release.mkdir()
    archive = release / f"cdm-{VERSION}-linux-{ARCH}.tar.gz"
    with tarfile.open(archive, "w:gz") as bundle:
        bundle.add(source, arcname=f"cdm-{VERSION}")
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    (release / "SHA256SUMS.txt").write_text(
        f"{digest}  {archive.name}\n", encoding="utf-8"
    )


def run_installer(prefix: pathlib.Path, root: pathlib.Path, release: pathlib.Path,
                  *extra: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [
            "bash",
            str(INSTALLER),
            "--version",
            VERSION,
            "--arch",
            ARCH,
            "--base-url",
            release.as_uri(),
            "--prefix",
            str(prefix),
            "--root",
            str(root),
            *extra,
        ],
        text=True,
        capture_output=True,
        check=False,
    )


def main() -> None:
    with tempfile.TemporaryDirectory(prefix="cdm-install-sh-") as temp:
        directory = pathlib.Path(temp)
        make_release(directory)
        release = directory / "release"
        prefix = directory / "prefix"
        root = directory / "bundle"

        result = run_installer(prefix, root, release)
        assert result.returncode == 0, result.stdout + result.stderr

        current = root / "current"
        assert current.is_symlink()
        assert os.readlink(current) == f"versions/{VERSION}"
        installed = root / "versions" / VERSION
        assert (installed / "bin" / "cdm").is_file()
        assert (installed / "share" / "cdm" / "install-source").read_text() == "portable\n"
        assert (prefix / "bin" / "cdm").is_symlink()
        assert os.readlink(prefix / "bin" / "cdm") == str(
            root / "current" / "bin" / "cdm"
        )

        duplicate = run_installer(prefix, root, release)
        assert duplicate.returncode != 0
        assert "already exists" in duplicate.stderr

        replaced = run_installer(prefix, root, release, "--force")
        assert replaced.returncode == 0, replaced.stdout + replaced.stderr

        # A modified archive must be rejected before extraction.
        archive = release / f"cdm-{VERSION}-linux-{ARCH}.tar.gz"
        archive.write_bytes(archive.read_bytes() + b"tampered")
        other_root = directory / "bundle-bad"
        mismatch = run_installer(prefix, other_root, release)
        assert mismatch.returncode != 0
        assert "checksum mismatch" in mismatch.stderr
        assert not (other_root / "versions").exists()

        # Missing checksum entry must also fail closed.
        (release / "SHA256SUMS.txt").write_text("", encoding="utf-8")
        missing = run_installer(prefix, directory / "bundle-missing", release)
        assert missing.returncode != 0
        assert "no SHA-256 entry" in missing.stderr

        help_result = subprocess.run(
            ["bash", str(INSTALLER), "--help"],
            text=True,
            capture_output=True,
            check=False,
        )
        assert help_result.returncode == 0
        assert "checksum" in help_result.stdout.lower()


if __name__ == "__main__":
    try:
        main()
    except AssertionError as error:
        print(error, file=sys.stderr)
        raise
