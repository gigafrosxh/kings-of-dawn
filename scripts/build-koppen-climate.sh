#!/usr/bin/env bash
# Builds the shipped climate raster from the verified Köppen-Geiger archive
# (Beck et al. 2023, figshare v2, source K in data/sources/manifest.json).
# The raster is not committed; scripts/stage-data-asset.sh K copies it into
# the Unreal project when packaging.
#
# Usage: scripts/build-koppen-climate.sh <koppen_geiger_tif.zip> [output-dir]
# Needs: python3 -m pip install -r scripts/requirements-koppen.txt
set -euo pipefail
cd "$(dirname "$0")/.."
archive=${1:?usage: scripts/build-koppen-climate.sh <koppen_geiger_tif.zip> [output-dir]}
out=${2:-$(dirname "$archive")}
python=${PYTHON:-python3}
expected=$(python3 -I -c 'import json
m=json.load(open("data/sources/manifest.json"))
print(next(s for s in m["sources"] if s["id"]=="K")["files"][0]["sha256"])')
actual=$(shasum -a 256 "$archive" | cut -d' ' -f1)
if [[ "$actual" != "$expected" ]]; then
  echo "Köppen archive checksum mismatch: $actual != $expected" >&2
  exit 1
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
unzip -q -j "$archive" 1991_2020/koppen_geiger_0p1.tif -d "$work"
"$python" scripts/build-koppen-climate.py "$work/koppen_geiger_0p1.tif" \
  "$out/koppen_geiger_1991_2020_3600x1800_u8.raw"
