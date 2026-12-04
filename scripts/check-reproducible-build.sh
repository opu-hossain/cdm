#!/usr/bin/env bash
# Build the core twice with fixed inputs and compare the resulting binaries.
# This is an optional maintainer check; CI does not run it because it compiles
# the whole tree twice. See docs/reproducible-builds.md.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

epoch="${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct)}"
work="$(mktemp -d "${TMPDIR:-/tmp}/cdm-reproducible-XXXXXX")"
trap 'rm -rf "$work"' EXIT

targets=(cdm cdm_native_host)
if [[ -n "${CDM_REPRO_TARGETS:-}" ]]; then
    read -r -a targets <<<"$CDM_REPRO_TARGETS"
fi

for pass in one two; do
    build="$work/build-$pass"
    SOURCE_DATE_EPOCH="$epoch" cmake -S "$ROOT" -B "$build" \
        -DCMAKE_BUILD_TYPE=Release \
        -DBUILD_TESTING=OFF \
        -DDOWNLOADMGR_REPRODUCIBLE_BUILD=ON \
        >/dev/null
    SOURCE_DATE_EPOCH="$epoch" cmake --build "$build" -j"$(nproc)" \
        --target "${targets[@]}" >/dev/null
done

status=0
for target in "${targets[@]}"; do
    first="$work/build-one/$target"
    second="$work/build-two/$target"
    if [[ ! -f "$first" || ! -f "$second" ]]; then
        printf 'missing %s in one of the builds\n' "$target" >&2
        status=1
        continue
    fi
    a="$(sha256sum "$first" | cut -d' ' -f1)"
    b="$(sha256sum "$second" | cut -d' ' -f1)"
    if [[ "$a" == "$b" ]]; then
        printf 'reproducible: %s %s\n' "$target" "$a"
    else
        printf 'DIFFERS: %s\n  pass one: %s\n  pass two: %s\n' \
            "$target" "$a" "$b" >&2
        status=1
    fi
done
exit "$status"
