#!/usr/bin/env python3
"""Phase 7 hardening checks: SBOM, rollout controls, policy docs, automation."""

from __future__ import annotations

import json
import pathlib
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
VERSION = ROOT / "scripts" / "version.py"
MANIFEST = ROOT / "scripts" / "gen-update-manifest.py"
SBOM = ROOT / "scripts" / "gen-sbom.py"


def read(name: str) -> str:
    return (ROOT / name).read_text(encoding="utf-8")


def check_docs() -> None:
    security = read("SECURITY.md")
    for needle in ("Supported versions", "min_supported", "3 business days",
                   "docs/security-response.md"):
        assert needle in security, f"SECURITY.md missing {needle!r}"

    key_rotation = read("docs/key-rotation.md")
    for needle in ("Rotating a tag key", "Compromised tag key",
                   "Rotating the manifest key", "Revoke"):
        assert needle in key_rotation, f"key rotation runbook missing {needle!r}"

    deprecation = read("docs/deprecation-policy.md")
    for needle in ("two minor", "min_supported", "IPC", "Database", "kill_switch"):
        assert needle in deprecation, f"deprecation policy missing {needle!r}"

    reproducible = read("docs/reproducible-builds.md")
    for needle in ("SOURCE_DATE_EPOCH", "scripts/gen-sbom.py",
                   "check-reproducible-build.sh", "SLSA"):
        assert needle in reproducible, f"reproducible docs missing {needle!r}"

    response = read("docs/security-response.md")
    for needle in ("Triage and severity", "Disclosure", "Dependabot"):
        assert needle in response, f"security response missing {needle!r}"


def check_automation() -> None:
    dependabot = read(".github/dependabot.yml")
    assert "github-actions" in dependabot
    assert "/cdm-gui" in dependabot
    assert "weekly" in dependabot
    try:
        import yaml  # noqa: PLC0415
    except ImportError:
        pass
    else:
        parsed = yaml.safe_load(dependabot)
        assert parsed["version"] == 2
        ecosystems = {item["package-ecosystem"] for item in parsed["updates"]}
        assert ecosystems == {"github-actions", "cargo"}


def check_release_workflow() -> None:
    workflow = read(".github/workflows/release.yml")
    for needle in (
        "scripts/verify-release-tag.py",
        "gen-sbom.py",
        "actions/attest-build-provenance@v2",
        "SOURCE_DATE_EPOCH",
        "DOWNLOADMGR_REPRODUCIBLE_BUILD",
        "--kill-switch",
    ):
        assert needle in workflow, f"release workflow missing {needle!r}"
    assert '--min-supported "$RELEASE_VERSION"' not in workflow, (
        "the workflow must let gen-update-manifest.py apply the support policy"
    )

    cmake = read("CMakeLists.txt")
    assert "DOWNLOADMGR_REPRODUCIBLE_BUILD" in cmake
    assert (ROOT / "scripts/check-reproducible-build.sh").stat().st_mode & 0o111


def check_version_policy() -> None:
    cases = {
        "0.4.1": "0.3.0",
        "0.3.1": "0.2.0",
        "0.1.9": "0.0.0",
        "0.0.1": "0.0.0",
        "1.4.2": "1.3.0",
        "2.0.1": "2.0.0",
        "0.4.0-rc1": "0.3.0",
        "1.4.2-rc1+build.5": "1.3.0",
        "2.0.0-rc1": "2.0.0",
    }
    for version, expected in cases.items():
        result = subprocess.run(
            [sys.executable, "-c",
             "import sys; sys.path.insert(0, 'scripts'); "
             "import version; print(version.minimum_supported(sys.argv[1]))",
             version],
            cwd=ROOT,
            text=True,
            capture_output=True,
            check=True,
        )
        assert result.stdout.strip() == expected, (version, result.stdout)


def check_manifest_controls() -> None:
    with tempfile.TemporaryDirectory(prefix="cdm-hardening-") as temp:
        directory = pathlib.Path(temp)
        assets = directory / "dist"
        assets.mkdir()
        (assets / "cdm-0.4.1-linux-x86_64.AppImage").write_bytes(b"image")
        (assets / "install.sh").write_text("#!/bin/sh\n", encoding="utf-8")
        out = directory / "manifests"
        result = subprocess.run(
            [sys.executable, "-B", str(MANIFEST),
             "--release-file", str(ROOT / ".release.toml"),
             "--assets", str(assets), "--out-dir", str(out),
             "--channel", "stable", "--version", "0.4.1",
             "--tag", "v0.4.1",
             "--notes-url", "https://example.invalid/releases/v0.4.1",
             "--base-url", "https://example.invalid/assets",
             "--rollout", "25", "--kill-switch",
             "--released-at", "2026-12-04T00:00:00Z"],
            text=True,
            capture_output=True,
            check=False,
        )
        assert result.returncode == 0, result.stdout + result.stderr
        manifest = json.loads((out / "update-stable.json").read_text())
        assert manifest["kill_switch"] is True
        assert manifest["rollout"] == 25
        assert manifest["min_supported"] == "0.3.0"
        assert manifest["assets"][0]["format"] == "appimage"
        assert subprocess.run(
            [sys.executable, "-B", str(MANIFEST), "--check",
             str(out / "update-stable.json")],
            capture_output=True,
            check=False,
        ).returncode == 0


def check_sbom() -> None:
    with tempfile.TemporaryDirectory(prefix="cdm-sbom-test-") as temp:
        directory = pathlib.Path(temp)
        assets = directory / "dist"
        assets.mkdir()
        (assets / "cdm-0.4.1-linux-x86_64.tar.gz").write_bytes(b"tarball")
        (assets / "install.sh").write_text("#!/bin/sh\n", encoding="utf-8")
        first = directory / "first.json"
        second = directory / "second.json"
        for output in (first, second):
            result = subprocess.run(
                [sys.executable, "-B", str(SBOM),
                 "--assets", str(assets), "--out", str(output),
                 "--version", "0.4.1", "--commit", "abc1234",
                 "--timestamp", "2026-12-04T00:00:00Z"],
                text=True,
                capture_output=True,
                check=False,
            )
            assert result.returncode == 0, result.stdout + result.stderr
        assert first.read_bytes() == second.read_bytes()
        document = json.loads(first.read_text())
        assert document["bomFormat"] == "CycloneDX"
        assert document["metadata"]["component"]["version"] == "0.4.1"
        names = {component["name"] for component in document["components"]}
        assert names == {"cdm-0.4.1-linux-x86_64.tar.gz", "install.sh"}
        assert subprocess.run(
            [sys.executable, "-B", str(SBOM), "--check", str(first)],
            capture_output=True,
            check=False,
        ).returncode == 0

        document["components"][0]["hashes"][0]["content"] = "not-a-hash"
        first.write_text(json.dumps(document), encoding="utf-8")
        assert subprocess.run(
            [sys.executable, "-B", str(SBOM), "--check", str(first)],
            capture_output=True,
            check=False,
        ).returncode != 0


def main() -> None:
    check_docs()
    check_automation()
    check_release_workflow()
    check_version_policy()
    check_manifest_controls()
    check_sbom()
    print("Phase 7 hardening checks passed")


if __name__ == "__main__":
    sys.exit(main())
