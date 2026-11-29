#!/usr/bin/env bash
# Stages the cached GEBCO terrain raster (source J); see stage-data-asset.sh.
# Usage: scripts/stage-gebco-terrain.sh <dir containing gebco_2026_terrain_4096x2048_i16le.raw>
set -euo pipefail
exec "$(dirname "$0")/stage-data-asset.sh" J "${1:?usage: scripts/stage-gebco-terrain.sh <cache-dir>}"
