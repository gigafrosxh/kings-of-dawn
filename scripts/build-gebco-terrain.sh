#!/usr/bin/env bash
# Rebuild the shipped GEBCO terrain raster from a verified GEBCO_2026 archive.
set -euo pipefail
cd "$(dirname "$0")/.."

archive=${1:?usage: scripts/build-gebco-terrain.sh <GEBCO_2026.zip> [output-dir]}
# The raster is not committed; it lives in the data cache next to the Cliopatria
# archive and scripts/stage-gebco-terrain.sh copies it into the Unreal project.
out=${2:-../data-cache/gebco-2026}
mkdir -p "$out"
python=${PYTHON:-python3}
expected=$("$python" -I -c 'import json
m=json.load(open("data/sources/manifest.json"))
s=next(s for s in m["sources"] if s["id"]=="J")
print(s["files"][0]["sha256"])')
actual=$(shasum -a 256 "$archive" | cut -d' ' -f1)
if [[ "$actual" != "$expected" ]]; then
  echo "GEBCO archive checksum mismatch: $actual != $expected" >&2
  exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
unzip -q -j "$archive" GEBCO_2026.nc -d "$work"
"$python" scripts/build-gebco-terrain.py "$work/GEBCO_2026.nc" \
  "$out/gebco_2026_terrain_4096x2048_i16le.raw"
