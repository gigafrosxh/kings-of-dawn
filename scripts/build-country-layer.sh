#!/usr/bin/env bash
# Builds the present-day country layer (sources L, M, N in data/sources/manifest.json)
# into <data-cache>/country-layer after checking the downloaded files' SHA-256.
# Output: ne_admin0_3600x1800_u8.raw (source L asset), countries.json (source M asset)
# and report.json (unmatched series, countries without values). Not committed;
# scripts/stage-data-asset.sh L|M copies the assets into the Unreal project.
#
# Usage: scripts/build-country-layer.sh <data-cache>
set -euo pipefail
cd "$(dirname "$0")/.."
cache=${1:?usage: scripts/build-country-layer.sh <data-cache>}
python=${PYTHON:-python3}
check() { # source-id path
  local expected actual
  expected=$(python3 -I -c 'import json,sys
m=json.load(open("data/sources/manifest.json"))
print(next(s for s in m["sources"] if s["id"]==sys.argv[1])["files"][0]["sha256"])' "$1")
  actual=$(shasum -a 256 "$2" | cut -d' ' -f1)
  [ "$actual" = "$expected" ] || { echo "checksum mismatch for $2: $actual != $expected" >&2; exit 1; }
}
countries=$cache/natural-earth-admin0-50m/ne_50m_admin_0_countries.zip
maddison=$cache/maddison-2023/mpd2023_web.xlsx
glottolog=$cache/glottolog-5.4/glottolog_languoid.csv.zip
check L "$countries"
check M "$maddison"
check N "$glottolog"
mkdir -p "$cache/country-layer"
"$python" -I scripts/build-country-data.py "$countries" "$cache/country-layer" \
  --maddison "$maddison" --glottolog "$glottolog" > "$cache/country-layer/report.json"
cat "$cache/country-layer/report.json"
