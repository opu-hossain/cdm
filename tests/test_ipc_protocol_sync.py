#!/usr/bin/env python3
"""The C daemon and the Rust client must agree on the IPC protocol version.

`cdm` probes `cdm-gui --ipc-version` before launching it, so a drifted constant
would make every GUI launch fail. Keep this check independent of a built tree.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path


def main() -> int:
    root = Path(__file__).resolve().parent.parent
    header = (root / "src" / "platform" / "ipc_protocol.h").read_text()
    client = (root / "cdm-gui" / "src" / "ipc" / "mod.rs").read_text()

    c_match = re.search(r"#define\s+IPC_PROTOCOL_VERSION\s+(\d+)", header)
    rust_match = re.search(
        r"pub const PROTOCOL_VERSION:\s*u16\s*=\s*(\d+)", client
    )
    if not c_match or not rust_match:
        sys.stderr.write("could not find both protocol version constants\n")
        return 1

    c_version = int(c_match.group(1))
    rust_version = int(rust_match.group(1))
    if c_version != rust_version:
        sys.stderr.write(
            "IPC protocol drift: ipc_protocol.h is v"
            f"{c_version}, cdm-gui is v{rust_version}\n"
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
