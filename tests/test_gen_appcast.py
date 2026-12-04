#!/usr/bin/env python3
"""The Sparkle appcast must be generated from the update manifest."""

from __future__ import annotations

import importlib.util
import json
import pathlib
import tempfile
from xml.etree import ElementTree as ET

ROOT = pathlib.Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts" / "gen-appcast.py"

spec = importlib.util.spec_from_file_location("gen_appcast", SCRIPT)
assert spec and spec.loader
appcast = importlib.util.module_from_spec(spec)
spec.loader.exec_module(appcast)

SPARKLE = appcast.SPARKLE_NS


def asset(os_name: str, arch: str, fmt: str, name: str) -> dict:
    return {
        "os": os_name,
        "arch": arch,
        "format": fmt,
        "url": f"https://example.invalid/{name}",
        "size": 42,
        "sha256": "0" * 64,
    }


def manifest(channel: str = "rc", version: str = "0.4.0-rc1") -> dict:
    return {
        "schema": 1,
        "channel": channel,
        "version": version,
        "tag": f"v{version}",
        "released_at": "2026-12-04T00:00:00Z",
        "min_supported": "0.2.0",
        "rollout": 100,
        "notes_url": "https://example.invalid/releases",
        "assets": [
            asset("linux", "x86_64", "appimage", "cdm.AppImage"),
            asset("windows", "x86_64", "zip", "cdm-windows.zip"),
            asset("macos", "universal", "zip", "cdm-macos.zip"),
            asset("macos", "aarch64", "dmg", "cdm-macos.dmg"),
        ],
    }


def main() -> None:
    assert appcast.build_number("0.4.0") == "40000"
    assert appcast.build_number("0.4.0-rc1") == "40501"
    assert appcast.build_number("0.4.0-rc2") == "40502"
    assert appcast.build_number("0.4.1") == "41000"
    assert int(appcast.build_number("0.4.0")) < int(
        appcast.build_number("0.4.0-rc1")
    )
    assert int(appcast.build_number("0.4.0-rc1")) < int(
        appcast.build_number("0.4.1")
    )

    with tempfile.TemporaryDirectory(prefix="cdm-appcast-") as temp:
        directory = pathlib.Path(temp)
        source = directory / "update-rc.json"
        output = directory / "appcast.xml"
        source.write_text(json.dumps(manifest()), encoding="utf-8")

        assert appcast.main(["--manifest", str(source), "--out", str(output)]) == 0
        tree = ET.parse(output)
        channel = tree.getroot().find("channel")
        assert channel is not None
        assert channel.find(f"{{{SPARKLE}}}channel").text == "rc"
        items = channel.findall("item")
        assert len(items) == 2
        urls = {item.find("enclosure").get("url") for item in items}  # type: ignore[union-attr]
        assert urls == {
            "https://example.invalid/cdm-macos.zip",
            "https://example.invalid/cdm-macos.dmg",
        }
        for item in items:
            version = item.find(f"{{{SPARKLE}}}version")
            assert version is not None and version.text == "40501"
            assert item.find(f"{{{SPARKLE}}}minimumSystemVersion").text == "11.0"  # type: ignore[union-attr]

        assert appcast.main(["--manifest", str(source), "--out", str(output),
                             "--arch", "aarch64", "--minimum-system-version", "12.0"]) == 0
        filtered = ET.parse(output).getroot().find("channel")
        assert filtered is not None
        assert len(filtered.findall("item")) == 2

        assert appcast.main(["--check", str(output)]) == 0

        missing_macos = manifest()
        missing_macos["assets"] = [
            a for a in missing_macos["assets"] if a["os"] != "macos"
        ]
        source.write_text(json.dumps(missing_macos), encoding="utf-8")
        assert appcast.main(["--manifest", str(source), "--out", str(output)]) == 1

        paused = manifest()
        paused["kill_switch"] = True
        source.write_text(json.dumps(paused), encoding="utf-8")
        assert appcast.main(["--manifest", str(source), "--out", str(output)]) == 1

        broken = directory / "broken.xml"
        broken.write_text("<rss><channel/></rss>", encoding="utf-8")
        assert appcast.main(["--check", str(broken)]) == 1


if __name__ == "__main__":
    main()
