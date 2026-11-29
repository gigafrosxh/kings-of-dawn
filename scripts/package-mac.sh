#!/usr/bin/env bash
# Reproducible macOS release package (Development, arm64).
# Usage: scripts/package-mac.sh <UE root> <Cliopatria cache dir> <version> [output dir]
# Example: scripts/package-mac.sh "/Volumes/ExterneSSD/Epic Games/UE_5.8" ~/kod-cache 0.2.1
# Output: KingsOfDawn-v<version>-macos-arm64-development.zip and SHA256SUMS.txt
set -euo pipefail
cd "$(dirname "$0")/.."
ue=${1:?UE root}
cache=${2:?Cliopatria cache dir}
version=${3:?version}
out=${4:-unreal/Saved/Release}

configured=$(sed -n 's/^VersionInfo=//p' unreal/Config/DefaultEngine.ini)
if [ "$configured" != "$version" ]; then
  echo "VersionInfo in DefaultEngine.ini is $configured, expected $version" >&2
  exit 1
fi

scripts/build-ffi.sh
scripts/build-atlas.sh "$cache"
rm -rf unreal/Saved/StagedBuilds
# -cmdline="-LLM": keeps UE's low-level memory tracker enabled from the start.
# Without it LLM disables itself during startup and the Development build
# crashes in ~3 % of launches (FLLMTracker::PopTag, #75/#77). Shipping builds
# compile LLM out and do not need this.
"$ue/Engine/Build/BatchFiles/RunUAT.sh" BuildCookRun \
  -project="$PWD/unreal/KingsOfDawn.uproject" -platform=Mac -clientconfig=Development \
  -build -cook -stage -pak -cmdline="-LLM" -unattended -utf8output
git checkout -q -- unreal/Config/DefaultEngine.ini 2>/dev/null || true

app=unreal/Saved/StagedBuilds/Mac/KingsOfDawn.app
grep -q -- "-LLM" "$app/Contents/UE/UECommandLine.txt" || { echo "UECommandLine.txt lacks -LLM" >&2; exit 1; }
mkdir -p "$out"
zip="KingsOfDawn-v$version-macos-arm64-development.zip"
rm -f "$out/$zip" "$out/SHA256SUMS.txt"
ditto -c -k --sequesterRsrc --keepParent "$app" "$out/$zip"
(cd "$out" && shasum -a 256 "$zip" > SHA256SUMS.txt && cat SHA256SUMS.txt)
