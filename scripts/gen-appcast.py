#!/usr/bin/env python3
"""Generate a Sparkle-compatible appcast from a cdm update manifest.

The update manifest is the single release feed. macOS clients can consume the
same release metadata through an appcast instead of cdm's own update checker:

    gen-appcast.py --manifest update-stable.json --out appcast.xml

Only macOS assets are emitted. The appcast intentionally carries no
``sparkle:edSignature``: cdm's manifest signature is an Ed25519 signature over
the asset SHA-256 digest, which is not Sparkle's file-signing format. Sign the
appcast with ``sign_update`` from the Sparkle distribution if Sparkle's own
signature verification is required; the manifest's SHA-256 and cdm's verifier
remain authoritative for the built-in updater.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from datetime import datetime, timezone
from email.utils import format_datetime
from pathlib import Path
from urllib.parse import urlparse
from xml.etree import ElementTree as ET

SPARKLE_NS = "http://www.andymatuschak.org/xml-namespaces/sparkle"
SEMVER = re.compile(
    r"^(?P<major>0|[1-9][0-9]*)\.(?P<minor>0|[1-9][0-9]*)"
    r"\.(?P<patch>0|[1-9][0-9]*)"
    r"(?:-(?P<pre>[0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$"
)
MACOS_FORMATS = {"zip": "application/zip", "dmg": "application/x-apple-diskimage"}
REQUIRED_KEYS = {
    "schema",
    "channel",
    "version",
    "tag",
    "released_at",
    "min_supported",
    "rollout",
    "notes_url",
    "assets",
}


class AppcastError(ValueError):
    """Invalid manifest or appcast input."""


def build_number(version: str) -> str:
    """Map a SemVer product version to a monotonic CFBundleVersion integer.

    Stable releases sort above their own RCs but below the next patch:
    0.4.0 < 0.4.0-rc1 < 0.4.1. Sparkle compares this numeric string.
    """
    match = SEMVER.match(version)
    if not match:
        raise AppcastError(f"invalid version {version!r}")
    major = int(match.group("major"))
    minor = int(match.group("minor"))
    patch = int(match.group("patch"))
    pre = match.group("pre") or ""
    suffix = 0
    if pre:
        rc = re.fullmatch(r"rc\.?([0-9]+)", pre)
        suffix = 500 + (int(rc.group(1)) if rc else 0)
    return str(major * 1_000_000 + minor * 10_000 + patch * 1_000 + suffix)


def _parse_time(value: str) -> datetime:
    try:
        parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError as error:
        raise AppcastError(f"invalid released_at {value!r}") from error
    if parsed.tzinfo is None:
        parsed = parsed.replace(tzinfo=timezone.utc)
    return parsed.astimezone(timezone.utc)


def _https_url(value: object, field: str) -> str:
    if not isinstance(value, str):
        raise AppcastError(f"{field} must be a string")
    parsed = urlparse(value)
    if parsed.scheme != "https" or not parsed.netloc:
        raise AppcastError(f"{field} must be an https URL")
    return value


def validate_manifest(manifest: object) -> dict:
    if not isinstance(manifest, dict):
        raise AppcastError("manifest must be a JSON object")
    missing = REQUIRED_KEYS - set(manifest)
    if missing:
        raise AppcastError(f"manifest is missing {', '.join(sorted(missing))}")
    if manifest["schema"] != 1:
        raise AppcastError(f"unsupported manifest schema {manifest['schema']!r}")
    if manifest["channel"] not in ("stable", "rc"):
        raise AppcastError(f"invalid channel {manifest['channel']!r}")
    if manifest.get("kill_switch") is True:
        raise AppcastError(
            "manifest kill_switch is set; do not publish an appcast for a "
            "paused release"
        )
    if not isinstance(manifest["version"], str):
        raise AppcastError("version must be a string")
    build_number(manifest["version"])
    if not isinstance(manifest["released_at"], str):
        raise AppcastError("released_at must be a string")
    _parse_time(manifest["released_at"])
    _https_url(manifest["notes_url"], "notes_url")
    assets = manifest["assets"]
    if not isinstance(assets, list) or not assets:
        raise AppcastError("assets must be a non-empty list")
    for index, asset in enumerate(assets):
        if not isinstance(asset, dict):
            raise AppcastError(f"assets[{index}] must be an object")
        for key in ("os", "arch", "format", "url", "size", "sha256"):
            if key not in asset:
                raise AppcastError(f"assets[{index}] is missing {key}")
        _https_url(asset["url"], f"assets[{index}].url")
        if not isinstance(asset["size"], int) or asset["size"] <= 0:
            raise AppcastError(f"assets[{index}].size must be positive")
        if not re.fullmatch(r"[0-9a-f]{64}", str(asset["sha256"])):
            raise AppcastError(f"assets[{index}].sha256 is not a hex digest")
    return manifest


def _macos_assets(manifest: dict, arch: str | None) -> list[dict]:
    assets = [
        asset
        for asset in manifest["assets"]
        if asset["os"] == "macos" and asset["format"] in MACOS_FORMATS
    ]
    if arch:
        assets = [
            asset for asset in assets if asset["arch"] in (arch, "universal")
        ]
    return assets


def generate(
    manifest: dict,
    *,
    arch: str | None = None,
    minimum_system_version: str = "11.0",
    title: str = "cdm",
) -> ET.Element:
    manifest = validate_manifest(manifest)
    assets = _macos_assets(manifest, arch)
    if not assets:
        raise AppcastError("manifest has no macOS zip or dmg asset")

    ET.register_namespace("sparkle", SPARKLE_NS)
    rss = ET.Element("rss", {"version": "2.0"})
    channel = ET.SubElement(rss, "channel")
    ET.SubElement(channel, "title").text = title
    ET.SubElement(channel, "link").text = manifest["notes_url"]
    ET.SubElement(channel, "description").text = (
        f"{title} {manifest['version']} release feed"
    )
    if manifest["channel"] != "stable":
        ET.SubElement(channel, f"{{{SPARKLE_NS}}}channel").text = manifest[
            "channel"
        ]

    published = format_datetime(_parse_time(manifest["released_at"]))
    for asset in assets:
        item = ET.SubElement(channel, "item")
        ET.SubElement(item, "title").text = f"{title} {manifest['version']}"
        ET.SubElement(item, "pubDate").text = published
        ET.SubElement(item, "link").text = manifest["notes_url"]
        ET.SubElement(item, f"{{{SPARKLE_NS}}}shortVersionString").text = (
            manifest["version"]
        )
        ET.SubElement(item, f"{{{SPARKLE_NS}}}version").text = build_number(
            manifest["version"]
        )
        ET.SubElement(item, f"{{{SPARKLE_NS}}}minimumSystemVersion").text = (
            minimum_system_version
        )
        ET.SubElement(item, f"{{{SPARKLE_NS}}}releaseNotesLink").text = (
            manifest["notes_url"]
        )
        ET.SubElement(
            item,
            "enclosure",
            {
                "url": asset["url"],
                "length": str(asset["size"]),
                "type": MACOS_FORMATS[asset["format"]],
            },
        )
    return rss


def write_appcast(root: ET.Element, path: Path) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    ET.indent(root)
    tree = ET.ElementTree(root)
    tree.write(path, encoding="utf-8", xml_declaration=True)


def check(path: Path, arch: str | None = None) -> list[str]:
    try:
        root = ET.parse(path).getroot()
    except (OSError, ET.ParseError) as error:
        return [f"{path}: {error}"]
    if root.tag != "rss":
        return [f"{path}: root element is not rss"]
    channel = root.find("channel")
    if channel is None:
        return [f"{path}: missing channel"]
    items = channel.findall("item")
    if not items:
        return [f"{path}: no items"]
    errors: list[str] = []
    for index, item in enumerate(items):
        version = item.find(f"{{{SPARKLE_NS}}}version")
        enclosure = item.find("enclosure")
        if version is None or not (version.text or "").isdigit():
            errors.append(f"{path}: item {index} has no numeric sparkle:version")
        if enclosure is None:
            errors.append(f"{path}: item {index} has no enclosure")
            continue
        url = enclosure.get("url") or ""
        if not url.startswith("https://"):
            errors.append(f"{path}: item {index} enclosure is not https")
        length = enclosure.get("length") or ""
        if not length.isdigit() or int(length) <= 0:
            errors.append(f"{path}: item {index} enclosure has no length")
    return errors


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", help="update manifest JSON")
    parser.add_argument("--out", help="appcast output path")
    parser.add_argument("--arch", help="only emit this architecture (or universal)")
    parser.add_argument(
        "--minimum-system-version",
        default="11.0",
        help="sparkle:minimumSystemVersion value (default: 11.0)",
    )
    parser.add_argument("--title", default="cdm", help="feed title")
    parser.add_argument(
        "--check",
        metavar="PATH",
        help="validate an existing appcast instead of generating one",
    )
    args = parser.parse_args(argv)

    try:
        if args.check:
            errors = check(Path(args.check), args.arch)
            if errors:
                for error in errors:
                    print(error, file=sys.stderr)
                return 1
            print(f"{args.check}: valid")
            return 0
        if not args.manifest or not args.out:
            parser.error("--manifest and --out are required to generate an appcast")
        manifest = json.loads(Path(args.manifest).read_text(encoding="utf-8"))
        root = generate(
            manifest,
            arch=args.arch,
            minimum_system_version=args.minimum_system_version,
            title=args.title,
        )
        write_appcast(root, Path(args.out))
        return 0
    except (OSError, json.JSONDecodeError, AppcastError) as error:
        print(f"appcast: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
