#!/usr/bin/env bash
# Copies a cached, derived data asset into unreal/Content/Atlas after checking
# its SHA-256 against data/sources/manifest.json (sources[id].shipped_asset).
# Derived rasters (GEBCO terrain J, Köppen climate K) are deliberately not
# committed; their build scripts write them into the data cache.
#
# Usage: scripts/stage-data-asset.sh <source-id> <dir containing the asset>
set -euo pipefail
cd "$(dirname "$0")/.."
id=${1:?usage: scripts/stage-data-asset.sh <source-id> <cache-dir>}
dir=${2:?usage: scripts/stage-data-asset.sh <source-id> <cache-dir>}
read -r name expected < <(python3 -I -c 'import json,sys
m=json.load(open("data/sources/manifest.json"))
a=next(s for s in m["sources"] if s["id"]==sys.argv[1])["shipped_asset"]
print(a["name"], a["sha256"])' "$id")
src="$dir/$name"
[ -f "$src" ] || { echo "missing $src (run the build script for source $id)" >&2; exit 1; }
actual=$(shasum -a 256 "$src" | cut -d' ' -f1)
if [ "$actual" != "$expected" ]; then
  echo "checksum mismatch for $src: $actual != $expected" >&2
  exit 1
fi
mkdir -p unreal/Content/Atlas
cp "$src" "unreal/Content/Atlas/$name"
echo "staged $name ($actual)"
