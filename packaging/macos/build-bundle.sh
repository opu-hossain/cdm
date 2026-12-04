#!/usr/bin/env bash
# Build a notarizable cdm.app from a cdm install prefix.
#
#   build-bundle.sh --prefix build/stage --version 0.4.0 --build 40000 \
#                   --arch universal --out dist
#
# Produces dist/cdm-<version>-macos-<arch>.zip (and a .dmg when hdiutil is
# available). Set CODESIGN_IDENTITY to sign the bundle with a Developer ID
# Application certificate before archiving.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

PREFIX=""
VERSION=""
BUILD_VERSION=""
ARCH="universal"
OUT_DIR="$ROOT_DIR/dist"
MINIMUM_SYSTEM_VERSION="11.0"

usage() {
  sed -n '2,10p' "$0" | sed 's/^# \{0,1\}//'
}

while (($#)); do
  case "$1" in
    --prefix) PREFIX="$2"; shift 2 ;;
    --version) VERSION="$2"; shift 2 ;;
    --build) BUILD_VERSION="$2"; shift 2 ;;
    --arch) ARCH="$2"; shift 2 ;;
    --out) OUT_DIR="$2"; shift 2 ;;
    --minimum-system-version) MINIMUM_SYSTEM_VERSION="$2"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "unknown argument: $1" >&2; usage >&2; exit 2 ;;
  esac
done

if [[ -z "$PREFIX" || -z "$VERSION" || -z "$BUILD_VERSION" ]]; then
  echo "--prefix, --version, and --build are required" >&2
  exit 2
fi
if [[ ! -d "$PREFIX" ]]; then
  echo "install prefix not found: $PREFIX" >&2
  exit 1
fi

APP="$OUT_DIR/cdm.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources/share/cdm"
cp "$ROOT_DIR/packaging/macos/Info.plist.in" "$APP/Contents/Info.plist"
python3 - "$APP/Contents/Info.plist" "$VERSION" "$BUILD_VERSION" \
  "$MINIMUM_SYSTEM_VERSION" <<'PY'
import pathlib
import sys

path = pathlib.Path(sys.argv[1])
version, build, minimum = sys.argv[2:5]
# CFBundleShortVersionString is up to three period-separated integers; the RC
# suffix stays in the archive/appcast version and the numeric CFBundleVersion.
base = version.split("-", 1)[0].split("+", 1)[0]
text = path.read_text(encoding="utf-8")
text = text.replace("@CDM_VERSION@", base)
text = text.replace("@CDM_BUILD_VERSION@", build)
text = text.replace("@CDM_MINIMUM_SYSTEM_VERSION@", minimum)
path.write_text(text, encoding="utf-8")
PY

for binary in cdm cdm-gui cdm_native_host; do
  if [[ -f "$PREFIX/bin/$binary" ]]; then
    cp "$PREFIX/bin/$binary" "$APP/Contents/MacOS/$binary"
  elif [[ -f "$PREFIX/$binary" ]]; then
    cp "$PREFIX/$binary" "$APP/Contents/MacOS/$binary"
  fi
done
if [[ -d "$PREFIX/share" ]]; then
  cp -R "$PREFIX/share/." "$APP/Contents/Resources/share/"
fi
if [[ -d "$PREFIX/lib" ]]; then
  mkdir -p "$APP/Contents/Frameworks"
  cp -R "$PREFIX/lib/." "$APP/Contents/Frameworks/"
fi

# The .app itself is the self-managed bundle. Do not write an install-source
# marker: cdm detects an app bundle from its path and keeps the updater
# enabled. A Homebrew cask or .pkg may override this with a managed marker.
rm -f "$APP/Contents/Resources/share/cdm/install-source"

if [[ -n "${CODESIGN_IDENTITY:-}" ]]; then
  codesign --force --deep --options runtime --timestamp \
    --sign "$CODESIGN_IDENTITY" "$APP"
  codesign --verify --deep --strict --verbose=2 "$APP"
fi

mkdir -p "$OUT_DIR"
ZIP="$OUT_DIR/cdm-$VERSION-macos-$ARCH.zip"
rm -f "$ZIP"
ditto -c -k --sequesterRsrc --keepParent "$APP" "$ZIP"

if command -v hdiutil >/dev/null 2>&1; then
  DMG="$OUT_DIR/cdm-$VERSION-macos-$ARCH.dmg"
  rm -f "$DMG"
  hdiutil create -quiet -volname "cdm $VERSION" -srcfolder "$APP" \
    -ov -format UDZO "$DMG"
fi

echo "bundle: $APP"
echo "zip:    $ZIP"
