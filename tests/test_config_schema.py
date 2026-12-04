#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Opu Hossain
"""Verify that generated config artifacts and shared fixtures stay in sync.

The C and Rust test suites both consume `tests/fixtures/config_golden.*`.
This test is the cross-language contract:

  * `config/schema.toml` is valid and has unique keys.
  * Regenerating produces byte-identical checked-in files.
  * The golden TOML and JSON describe the same values.
  * The generated reference and language artifacts mention every field.
"""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

try:
    import tomllib
except ModuleNotFoundError as error:  # pragma: no cover - Python < 3.11
    raise SystemExit("Python 3.11 or newer is required (tomllib)") from error


def main(root: Path) -> None:
    generator = root / "scripts" / "generate-config-schema.py"
    checked = subprocess.run(
        [sys.executable, str(generator), "--check"],
        cwd=root,
        capture_output=True,
        text=True,
    )
    assert checked.returncode == 0, checked.stdout + checked.stderr

    with (root / "config" / "schema.toml").open("rb") as handle:
        schema = tomllib.load(handle)
    with (root / "tests" / "fixtures" / "config_golden.toml").open("rb") as handle:
        golden_toml = tomllib.load(handle)
    with (root / "tests" / "fixtures" / "config_golden.json").open() as handle:
        golden_json = json.load(handle)

    version = schema["config_version"]
    assert golden_toml["config_version"] == version
    assert golden_json["config_version"] == version
    assert schema["schema_version"] >= 1

    keys = set()
    for field in schema["field"]:
        key = field["key"]
        assert key not in keys, f"duplicate schema key: {key}"
        keys.add(key)
        section, leaf = key.split(".", 1)

        if field.get("computed"):
            # Computed defaults (the download directory) depend on $HOME and
            # are intentionally omitted from the portable fixtures.
            assert leaf not in golden_toml.get(section, {})
            assert leaf not in golden_json.get(section, {})
            continue

        assert section in golden_toml, f"{key}: missing TOML section"
        assert section in golden_json, f"{key}: missing JSON section"
        toml_value = golden_toml[section][leaf]
        if key == "proxy.password":
            assert field.get("secret"), "proxy.password must be marked secret"
            assert "password" not in golden_json["proxy"]
            assert golden_json["proxy"]["has_password"] is bool(toml_value)
            continue
        assert golden_json[section][leaf] == toml_value, f"{key} differs"

        if field.get("type") == "integer" and field.get("choices") is None:
            assert field["min"] <= toml_value <= field["max"], key
        if field.get("type") == "string" and field.get("choices") is None:
            assert len(toml_value) <= field["max_length"], key

    # Nothing in the golden JSON may be an unknown setting.
    for section, values in golden_json.items():
        if section == "config_version":
            continue
        assert isinstance(values, dict), section
        for leaf in values:
            assert f"{section}.{leaf}" in keys or (
                section == "proxy" and leaf == "has_password"
            ), f"unexpected golden setting: {section}.{leaf}"

    docs = (root / "docs" / "config.md").read_text()
    c_header = (root / "src" / "utils" / "config_schema.h").read_text()
    rust_module = (root / "cdm-gui" / "src" / "config_schema.rs").read_text()
    for field in schema["field"]:
        key = field["key"]
        assert f"`{key}`" in docs, f"docs/config.md is missing {key}"
        macro = "CDM_CONFIG_" + key.replace(".", "_").upper()
        rust = key.replace(".", "_").upper()
        assert macro in c_header, f"config_schema.h is missing {macro}"
        assert rust in rust_module, f"config_schema.rs is missing {rust}"


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: test_config_schema.py REPO_ROOT")
    main(Path(sys.argv[1]).resolve())
