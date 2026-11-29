#!/usr/bin/env bash
# Builds the macOS installer disk image from a packaged KingsOfDawn.app.
# Usage: scripts/make-dmg.sh <KingsOfDawn.app> <version> <configuration> [output dir]
# Example: scripts/make-dmg.sh unreal/Saved/StagedBuilds/Mac/KingsOfDawn.app 0.2.1 Shipping
# Output: KingsOfDawn-v<version>-macos-arm64-<configuration>.dmg (configuration lowercased)
#
# The image holds the app, a link to /Applications and docs/install/LIESMICH.txt.
# The app is self-contained (engine runtime, statically linked Rust core, atlas in
# the pak), so nothing else is installed. After building, the script mounts the
# image read-only and checks: app present, signature valid, version matches,
# bundled atlas present.
set -euo pipefail
cd "$(dirname "$0")/.."
app=${1:?path to KingsOfDawn.app}
version=${2:?version}
config=${3:?configuration, e.g. Development or Shipping}
out=${4:-unreal/Saved/Release}

[ -d "$app/Contents/MacOS" ] || { echo "not an app bundle: $app" >&2; exit 1; }
bundle_version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")
if [ "$bundle_version" != "$version" ]; then
  echo "CFBundleShortVersionString is $bundle_version, expected $version" >&2
  exit 1
fi

cfg=$(printf '%s' "$config" | tr '[:upper:]' '[:lower:]')
name="KingsOfDawn-v$version-macos-arm64-$cfg.dmg"
volname="Kings of Dawn $version"
mkdir -p "$out"
out=$(cd "$out" && pwd)

work=$(mktemp -d)
mnt=""
cleanup() {
  [ -n "$mnt" ] && hdiutil detach -quiet "$mnt" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

src="$work/src"
mkdir "$src"
# ditto keeps the code signature and extended attributes intact.
ditto "$app" "$src/KingsOfDawn.app"
ln -s /Applications "$src/Programme"
cp docs/install/LIESMICH.txt "$src/LIESMICH.txt"

rm -f "$out/$name"
hdiutil create -quiet -volname "$volname" -srcfolder "$src" -fs HFS+ \
  -format UDZO -imagekey zlib-level=9 "$out/$name"
hdiutil verify -quiet "$out/$name"

# Self-test on the mounted image.
mnt="$work/mnt"
mkdir "$mnt"
hdiutil attach -quiet -readonly -nobrowse -mountpoint "$mnt" "$out/$name"
img_app="$mnt/KingsOfDawn.app"
# Shipping builds name the executable KingsOfDawn-Mac-Shipping; read it from the bundle.
exe=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$img_app/Contents/Info.plist")
[ -x "$img_app/Contents/MacOS/$exe" ] || { echo "app missing in image" >&2; exit 1; }
[ "$(readlink "$mnt/Programme")" = /Applications ] || { echo "Applications link missing" >&2; exit 1; }
[ -f "$mnt/LIESMICH.txt" ] || { echo "LIESMICH.txt missing" >&2; exit 1; }
codesign --verify --deep --strict "$img_app"
[ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$img_app/Contents/Info.plist")" = "$version" ]
pak="$img_app/Contents/UE/KingsOfDawn/Content/Paks/KingsOfDawn-Mac.pak"
LC_ALL=C grep -q -a "cliopatria.koda" "$pak" || { echo "atlas cliopatria.koda not in pak" >&2; exit 1; }
hdiutil detach -quiet "$mnt"
mnt=""

echo "$out/$name"
