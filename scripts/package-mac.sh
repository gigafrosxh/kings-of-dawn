#!/usr/bin/env bash
# Reproducible macOS release package (arm64).
# Usage: scripts/package-mac.sh <UE root> <Cliopatria cache dir> <version> [Shipping|Development] [output dir]
# Example: scripts/package-mac.sh "/Volumes/ExterneSSD/Epic Games/UE_5.8" ~/kod-cache 0.2.1
#
# Releases use Shipping (default): UE 5.8.4 Development builds crash in ~3 % of
# launches inside the engine's low-level memory tracker (LLM, #75/#77); Shipping
# compiles LLM out. Development stays available for log-based debugging.
#
# Output (release assets): KingsOfDawn-v<version>-macos-arm64-<config>.dmg and
# SHA256SUMS.txt, built by scripts/make-dmg.sh. Without make-dmg.sh a ZIP is
# produced instead (development fallback, not a release asset).
set -euo pipefail
cd "$(dirname "$0")/.."
ue=${1:?UE root}
cache=${2:?Cliopatria cache dir}
version=${3:?version}
config=${4:-Shipping}
out=${5:-unreal/Saved/Release}
case "$config" in
  Shipping) app=unreal/Saved/StagedBuilds/Mac/KingsOfDawn-Mac-Shipping.app ;;
  Development) app=unreal/Saved/StagedBuilds/Mac/KingsOfDawn.app ;;
  *) echo "unknown configuration $config" >&2; exit 1 ;;
esac
lower=$(echo "$config" | tr '[:upper:]' '[:lower:]')

configured=$(sed -n 's/^VersionInfo=//p' unreal/Config/DefaultEngine.ini)
if [ "$configured" != "$version" ]; then
  echo "VersionInfo in DefaultEngine.ini is $configured, expected $version" >&2
  exit 1
fi

scripts/build-ffi.sh
scripts/build-atlas.sh "$cache"
scripts/stage-gebco-terrain.sh "$(dirname "$cache")/gebco-2026"
scripts/stage-data-asset.sh K "$(dirname "$cache")/koppen-geiger-v2"
scripts/stage-data-asset.sh L "$(dirname "$cache")/country-layer"
scripts/stage-data-asset.sh M "$(dirname "$cache")/country-layer"
rm -rf unreal/Saved/StagedBuilds
"$ue/Engine/Build/BatchFiles/RunUAT.sh" BuildCookRun \
  -project="$PWD/unreal/KingsOfDawn.uproject" -platform=Mac -clientconfig="$config" \
  -build -cook -stage -pak -unattended -utf8output
# Editor/UAT runs append an AndroidFileServer block (with a token) to DefaultEngine.ini.
git checkout -q -- unreal/Config/DefaultEngine.ini 2>/dev/null || true
[ -d "$app" ] || { echo "missing $app" >&2; exit 1; }

mkdir -p "$out"
rm -f "$out"/KingsOfDawn-v"$version"-macos-arm64-* "$out/SHA256SUMS.txt"
# --- release assets (hook: every asset added here goes into SHA256SUMS.txt) ---
assets=()
if [ -x scripts/make-dmg.sh ]; then
  scripts/make-dmg.sh "$app" "$version" "$config" "$out"
  assets+=("KingsOfDawn-v$version-macos-arm64-$lower.dmg")
else
  echo "scripts/make-dmg.sh not found: writing a ZIP (not a release asset)" >&2
  ditto -c -k --sequesterRsrc --keepParent "$app" "$out/KingsOfDawn-v$version-macos-arm64-$lower.zip"
  assets+=("KingsOfDawn-v$version-macos-arm64-$lower.zip")
fi
(cd "$out" && shasum -a 256 "${assets[@]}" > SHA256SUMS.txt && cat SHA256SUMS.txt)
