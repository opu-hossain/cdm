#!/usr/bin/env python3
"""Generate GitHub release notes from the commits between release tags."""

import argparse
import re
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent
RELEASE_TAG = re.compile(r"v(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}(?:-rc[1-9][0-9]*)?")


def git(repo: Path, *args: str) -> str:
    return subprocess.run(
        ["git", "-C", str(repo), *args],
        check=True, capture_output=True, text=True, encoding="utf-8", errors="replace",
    ).stdout.rstrip("\n")


def release_notes(repo: Path, tag: str) -> str:
    if not RELEASE_TAG.fullmatch(tag):
        raise ValueError(f"invalid release tag {tag!r}")
    if git(repo, "rev-parse", "--is-shallow-repository") == "true":
        raise ValueError("a full checkout with release tags is required")

    current = git(repo, "rev-parse", "--verify", f"refs/tags/{tag}^{{commit}}")
    refs = git(repo, "for-each-ref", "--sort=-version:refname",
               "--format=%(refname:lstrip=2) %(objectname) %(*objectname)", "refs/tags")
    tags_by_commit = {}
    for line in refs.splitlines():
        name, object_id, *peeled = line.split()
        if RELEASE_TAG.fullmatch(name):
            tags_by_commit.setdefault(peeled[0] if peeled else object_id, name)

    previous = next((commit for commit in
                     git(repo, "rev-list", "--first-parent", current).splitlines()[1:]
                     if commit in tags_by_commit), None)
    if previous:
        title = f"## Commits from {tags_by_commit[previous]} to {tag}"
        revision = f"{previous}..{current}"
    else:
        title = f"## Commits through {tag}"
        revision = current

    lines = [title, ""]
    for line in git(repo, "log", "--no-notes", "--format=%h%x09%s", revision).splitlines():
        sha, subject = line.split("\t", 1)
        safe_subject = re.sub(r"([\\!\[\]`*_<>~])", r"\\\1", subject)
        lines.append(f"- `{sha}` {safe_subject}")
    return "\n".join(lines if len(lines) > 2 else [*lines, "No commits in this release."])


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tag", help="current release tag")
    parser.add_argument("--repo", type=Path, default=ROOT)
    args = parser.parse_args()
    try:
        print(release_notes(args.repo, args.tag))
    except (OSError, subprocess.CalledProcessError, ValueError) as error:
        detail = error.stderr.strip() if isinstance(error, subprocess.CalledProcessError) else error
        print(f"release notes: {detail}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
