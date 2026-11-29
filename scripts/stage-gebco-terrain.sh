#!/usr/bin/env bash
# Copies the cached GEBCO terrain raster into unreal/Content/Atlas after checking
# its SHA-256 against data/sources/manifest.json (source J, shipped_asset).
# The raster is derived from the 4 GB GEBCO_2026 archive by
# scripts/build-gebco-terrain.sh and is deliberately not committed.
#
# Usage: scripts/stage-gebco-terrain.sh <dir containing gebco_2026_terrain_4096x2048_i16le.raw>
set -euo pipefail
cd "$(dirname "$0")/.."
dir=${1:?usage: scripts/stage-gebco-terrain.sh <cache-dir>}
read -r name expected < <(python3 -I -c 'import json
m=json.load(open("data/sources/manifest.json"))
a=next(s for s in m["sources"] if s["id"]=="J")["shipped_asset"]
print(a["name"], a["sha256"])')
src="$dir/$name"
[ -f "$src" ] || { echo "missing GEBCO raster $src (run scripts/build-gebco-terrain.sh)" >&2; exit 1; }
actual=$(shasum -a 256 "$src" | cut -d' ' -f1)
if [ "$actual" != "$expected" ]; then
  echo "checksum mismatch for $src: $actual != $expected" >&2
  exit 1
fi
mkdir -p unreal/Content/Atlas
cp "$src" "unreal/Content/Atlas/$name"
echo "staged $name ($actual)"
