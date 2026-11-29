#!/usr/bin/env bash
# Builds the shipped atlas file from the locally cached Cliopatria archive.
# The archive is not in the repository; its sha256 is pinned in
# data/sources/manifest.json (#57) and verified here before importing.
#
# Usage: scripts/build-atlas.sh <dir containing cliopatria-v0.2.2.zip> [current-year]
# Output: unreal/Content/Atlas/cliopatria.koda (+ import/acceptance report in
#         unreal/Saved/Atlas/). Fails if the checksum or the F-02 acceptance fails.
set -euo pipefail
cd "$(dirname "$0")/.."
cache=${1:?usage: scripts/build-atlas.sh <cache-dir> [current-year]}
year=${2:-$(date +%Y)}
archive="$cache/cliopatria-v0.2.2.zip"
expected=$(python3 -I -c 'import json,sys
m=json.load(open("data/sources/manifest.json"))
f=[f for s in m["sources"] if s["id"]=="A" for f in s["files"] if f["name"]=="cliopatria-v0.2.2.zip"][0]
print(f["sha256"])')
actual=$(shasum -a 256 "$archive" | cut -d' ' -f1)
if [ "$actual" != "$expected" ]; then
  echo "checksum mismatch for $archive: $actual != $expected" >&2
  exit 1
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
unzip -q -j "$archive" '*/cliopatria.geojson.zip' -d "$work"
unzip -q "$work/cliopatria.geojson.zip" -d "$work"
cargo build --manifest-path rust/Cargo.toml -p kod-atlas-import --release --locked -q
tool=rust/target/release/kod-atlas-import
mkdir -p unreal/Content/Atlas unreal/Saved/Atlas
"$tool" data/import/cliopatria-v0.2.2.json data/sources/manifest.json "$work/cliopatria.geojson" \
  unreal/Content/Atlas/cliopatria.koda unreal/Saved/Atlas/import-report.txt > /dev/null
"$tool" check unreal/Content/Atlas/cliopatria.koda "$year" | tee unreal/Saved/Atlas/acceptance.txt | tail -1
echo "built unreal/Content/Atlas/cliopatria.koda"
