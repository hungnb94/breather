#!/bin/sh
# Checks the disk image that users download: what is in it, that the app runs on
# every Mac, and that it has the version of Cargo.toml.
#   check-dmg.sh IMAGE
set -eu

image=$1
version=$(sh "$(dirname "$0")/package-version.sh" < Cargo.toml)
volume=$(mktemp -d)
hdiutil attach -quiet -readonly -nobrowse -mountpoint "$volume" "$image"
trap 'hdiutil detach -quiet "$volume" && rmdir "$volume"' EXIT

fail() {
    echo "disk image check: $*" >&2
    exit 1
}

contents=$volume/Breather.app/Contents
[ "$(readlink "$volume/Applications")" = /Applications ] || fail "no link to Applications"
codesign --verify --strict "$volume/Breather.app" || fail "the signature is broken"
for arch in arm64 x86_64; do
    lipo "$contents/MacOS/Breather" -verify_arch "$arch" || fail "not built for $arch"
done
[ -f "$contents/Resources/Metadata.appintents/extract.actionsdata" ] ||
    fail "no actions for Shortcuts"
packed=$(plutil -extract CFBundleShortVersionString raw "$contents/Info.plist")
[ "$packed" = "$version" ] || fail "the app has version $packed, Cargo.toml has $version"
echo "$image has Breather $version for arm64 and x86_64"
