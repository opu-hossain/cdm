#!/usr/bin/env python3
"""Phase 6 packaging definitions stay structurally valid.

These checks do not build an MSI or a macOS bundle (that needs native runners);
they catch broken manifests, plists, and WiX XML before a release attempt.
"""

from __future__ import annotations

import pathlib
import plistlib
import sys
from xml.etree import ElementTree as ET

ROOT = pathlib.Path(__file__).resolve().parents[1]


def check_winget() -> None:
    try:
        import yaml
    except ImportError:
        print("skipping winget manifests: PyYAML not available")
        return

    directory = ROOT / "packaging" / "windows" / "winget"
    version = yaml.safe_load(
        (directory / "OpuHossain.cdm.yaml").read_text(encoding="utf-8")
    )
    assert version["PackageIdentifier"] == "OpuHossain.cdm"
    assert version["PackageVersion"] == "@CDM_VERSION@"
    assert version["ManifestType"] == "version"

    installer = yaml.safe_load(
        (directory / "OpuHossain.cdm.installer.yaml").read_text(encoding="utf-8")
    )
    assert installer["InstallerType"] == "msi"
    assert installer["Scope"] == "user"
    installers = installer["Installers"]
    assert {entry["Architecture"] for entry in installers} == {"x64", "arm64"}
    for entry in installers:
        assert entry["InstallerUrl"].startswith("https://")
        assert "-windows-" in entry["InstallerUrl"]
        assert entry["InstallerSha256"] == (
            "@CDM_SHA256_X64@" if entry["Architecture"] == "x64" else "@CDM_SHA256_ARM64@"
        )

    locale = yaml.safe_load(
        (directory / "OpuHossain.cdm.locale.en-US.yaml").read_text(encoding="utf-8")
    )
    assert locale["PackageIdentifier"] == "OpuHossain.cdm"
    assert locale["License"] == "MIT"
    assert locale["ManifestType"] == "defaultLocale"


def check_macos() -> None:
    template = (ROOT / "packaging" / "macos" / "Info.plist.in").read_text(
        encoding="utf-8"
    )
    rendered = (
        template.replace("@CDM_VERSION@", "0.4.0")
        .replace("@CDM_BUILD_VERSION@", "40501")
        .replace("@CDM_MINIMUM_SYSTEM_VERSION@", "11.0")
    )
    plist = plistlib.loads(rendered.encode("utf-8"))
    assert plist["CFBundleIdentifier"] == "io.github.opu_hossain.cdm"
    assert plist["CFBundleExecutable"] == "cdm-gui"
    assert plist["CFBundleShortVersionString"] == "0.4.0"
    assert plist["CFBundleVersion"] == "40501"
    assert plist["LSMinimumSystemVersion"] == "11.0"

    for name in ("build-bundle.sh", "build-pkg.sh", "notarize.sh"):
        script = ROOT / "packaging" / "macos" / name
        assert script.exists(), name
        assert script.stat().st_mode & 0o111, f"{name} is not executable"
        text = script.read_text(encoding="utf-8")
        assert "set -euo pipefail" in text, name
    assert "install-source" in (ROOT / "packaging" / "macos" / "build-pkg.sh").read_text(
        encoding="utf-8"
    )


def check_wix() -> None:
    path = ROOT / "packaging" / "windows" / "cdm.wxs"
    root = ET.parse(path).getroot()
    namespace = "{http://wixtoolset.org/schemas/v4/wxs}"
    package = root.find(f"{namespace}Package")
    assert package is not None
    assert package.get("Scope") == "perUser"
    upgrade = package.get("UpgradeCode")
    assert upgrade and len(upgrade) == 36
    text = path.read_text(encoding="utf-8")
    assert "InstallSourceMarker" in text
    assert "$(var.SourceDir)" in text


def main() -> None:
    check_winget()
    check_macos()
    check_wix()
    print("update packaging definitions are valid")


if __name__ == "__main__":
    sys.exit(main())
