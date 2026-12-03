#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

BUILD_DIR="${BUILD_DIR:-$ROOT_DIR/build}"
RELEASE_FILE="${RELEASE_FILE:-$ROOT_DIR/.release.toml}"

if [[ ! -f "$RELEASE_FILE" ]]; then
  echo "Release metadata file not found: $RELEASE_FILE" >&2
  exit 1
fi

CHANNEL="$(python3 "$ROOT_DIR/scripts/version.py" --release-file "$RELEASE_FILE" get channel)"
VERSION="$(python3 "$ROOT_DIR/scripts/version.py" --release-file "$RELEASE_FILE" get product)"

ARCH="$(dpkg --print-architecture)"
PACKAGE_NAME="cdm-${VERSION}-linux-${ARCH}.deb"

cmake -S "$ROOT_DIR" -B "$BUILD_DIR" -DBUILD_TESTING=ON -DCMAKE_BUILD_TYPE=Release
cmake --build "$BUILD_DIR" -j"${JOBS:-$(nproc)}"
ctest --test-dir "$BUILD_DIR" --output-on-failure
cpack --config "$BUILD_DIR/CPackConfig.cmake" -G DEB

PACKAGE_PATH="$(find "$ROOT_DIR" -maxdepth 1 -name '*.deb' -printf '%T@ %p\n' | sort -nr | head -n 1 | cut -d' ' -f2-)"
if [[ -z "$PACKAGE_PATH" ]]; then
  echo "No .deb package was generated." >&2
  exit 1
fi

RENAMED_PATH="$ROOT_DIR/$PACKAGE_NAME"
if [[ "$PACKAGE_PATH" != "$RENAMED_PATH" ]]; then
  mv "$PACKAGE_PATH" "$RENAMED_PATH"
fi
PACKAGE_PATH="$RENAMED_PATH"

( cd "$ROOT_DIR" && sha256sum "$PACKAGE_NAME" ) > "$ROOT_DIR/SHA256SUMS.txt"
ls -l "$PACKAGE_PATH" "$ROOT_DIR/SHA256SUMS.txt"

echo "Release channel: $CHANNEL"
echo "Version: $VERSION"
echo "Artifact created: $PACKAGE_PATH"
echo "Checksum file created: $ROOT_DIR/SHA256SUMS.txt"
