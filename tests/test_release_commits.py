#!/usr/bin/env python3
"""Release note ranges follow release tags on the mainline."""

from pathlib import Path
import subprocess
import sys
import tempfile

SCRIPT = Path(__file__).resolve().parents[1] / "scripts" / "release-commits.py"


def main() -> None:
    with tempfile.TemporaryDirectory(prefix="cdm-release-commits-") as directory:
        def git(*args):
            subprocess.run(["git", *args], cwd=directory, check=True, capture_output=True)

        def notes(tag):
            return subprocess.check_output(
                [sys.executable, "-B", str(SCRIPT), "--repo", directory, tag], text=True,
            )

        git("init", "-b", "main")
        git("config", "user.name", "Test")
        git("config", "user.email", "test@example.invalid")
        git("config", "commit.gpgSign", "false")
        git("config", "tag.gpgSign", "false")
        git("commit", "--allow-empty", "-m", "First release commit")
        git("tag", "v1.0.0")
        git("switch", "-c", "topic")
        git("commit", "--allow-empty", "-m", "Add media support")
        git("tag", "-a", "v9.0.0", "-m", "Topic tag")
        git("switch", "main")
        git("commit", "--allow-empty", "-m", "Update documentation")
        git("merge", "--no-ff", "topic", "-m", "Merge media feature")
        git("tag", "-a", "v1.1.0-rc1", "-m", "Release candidate")
        git("tag", "v1.1.0-rc2")
        git("commit", "--allow-empty", "-m", "After latest release")

        first = notes("v1.0.0")
        assert "Commits through v1.0.0" in first and "First release commit" in first
        current = notes("v1.1.0-rc1")
        assert "Commits from v1.0.0 to v1.1.0-rc1" in current
        for included in ("Merge media feature", "Add media support", "Update documentation"):
            assert included in current, current
        for excluded in ("First release commit", "After latest release", "v9.0.0", "v1.1.0-rc2"):
            assert excluded not in current, current


if __name__ == "__main__":
    main()
