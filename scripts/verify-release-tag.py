#!/usr/bin/env python3
"""Verify that a release tag is annotated and, when required, signed.

The release workflow calls this before building any package. A stable release
must carry a verifiable signature; an RC may be unsigned while the maintainer
sets up keys, but it still has to be an annotated tag on the release commit.

    verify-release-tag.py v0.4.0 --require-signed
    verify-release-tag.py --allow-unsigned

Signature verification is delegated to `git verify-tag`, so GPG and SSH
signatures work with the same trust configuration (`user.signingkey`,
`gpg.format`, and `gpg.ssh.allowedSignersFile`) that the maintainer uses to
create the tag. The key-rotation runbook is in docs/key-rotation.md.
"""

from __future__ import annotations

import argparse
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(Path(__file__).resolve().parent))
import version as version_service  # noqa: E402

SIGNATURE_MARKERS = (
    "-----BEGIN PGP SIGNATURE-----",
    "-----BEGIN SSH SIGNATURE-----",
)


class TagError(RuntimeError):
    """A missing, lightweight, or invalid release tag."""


def _git(repo: Path, *args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["git", "-C", str(repo), *args],
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=False,
    )


def expected_tag(release_file: Path) -> str:
    return version_service.load_release(release_file).tag


def tag_type(repo: Path, tag: str) -> str | None:
    result = _git(repo, "cat-file", "-t", f"refs/tags/{tag}")
    return result.stdout.strip() if result.returncode == 0 else None


def is_signed(repo: Path, tag: str) -> bool:
    result = _git(repo, "cat-file", "tag", tag)
    if result.returncode != 0:
        return False
    return any(marker in result.stdout for marker in SIGNATURE_MARKERS)


def verify_signature(repo: Path, tag: str) -> tuple[bool, str]:
    result = _git(repo, "verify-tag", tag)
    output = (result.stdout + result.stderr).strip()
    return result.returncode == 0, output


def verify(
    repo: Path,
    tag: str,
    *,
    require_signed: bool,
) -> list[str]:
    if not tag:
        raise TagError("no release tag was provided")
    kind = tag_type(repo, tag)
    if kind is None:
        raise TagError(f"release tag {tag} does not exist in {repo}")
    if kind != "tag":
        raise TagError(
            f"{tag} is a lightweight tag; create an annotated tag with "
            "`git tag -a` or `git tag -s`"
        )

    signed = is_signed(repo, tag)
    if not signed:
        if require_signed:
            raise TagError(
                f"{tag} is not signed; sign it with `git tag -s` and push the "
                "replacement tag (see docs/key-rotation.md)"
            )
        return [f"{tag} is annotated but unsigned (allowed for this channel)"]

    ok, output = verify_signature(repo, tag)
    if not ok:
        detail = output.splitlines()[0] if output else "git verify-tag failed"
        raise TagError(f"{tag} has an invalid signature: {detail}")
    return [f"{tag} is annotated and its signature is valid"]


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tag", nargs="?", help="tag to verify (defaults to .release.toml)")
    parser.add_argument(
        "--repo",
        default=str(ROOT),
        help="git repository to inspect (defaults to the checkout root)",
    )
    parser.add_argument(
        "--release-file",
        default=str(version_service.RELEASE_FILE),
        help="release metadata used when the tag argument is omitted",
    )
    parser.add_argument(
        "--require-signed",
        action="store_true",
        help="fail when the tag has no verifiable signature",
    )
    parser.add_argument(
        "--allow-unsigned",
        action="store_true",
        help="explicitly permit an annotated unsigned tag (the default)",
    )
    args = parser.parse_args(argv)

    if args.allow_unsigned and args.require_signed:
        print("release tag: both --allow-unsigned and --require-signed were set",
              file=sys.stderr)
        return 1

    repo = Path(args.repo).resolve()
    try:
        tag = args.tag or expected_tag(Path(args.release_file))
        messages = verify(repo, tag, require_signed=args.require_signed)
    except (OSError, TagError, version_service.VersionError) as error:
        print(f"release tag: {error}", file=sys.stderr)
        return 1

    for message in messages:
        print(f"release tag: {message}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
