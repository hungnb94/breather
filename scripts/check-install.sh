#!/bin/sh
# Checks that install.sh installs and opens the app, and that running it again
# updates it. It starts Breather and quits a running one, so it is for CI.
#   check-install.sh IMAGE
set -eu

root=$(mktemp -d)
mkdir -p "$root/releases/latest/download"
cp "$1" "$root/releases/latest/download/Breather.dmg"
export BREATHER_RELEASES="file://$root/releases"
export BREATHER_DIR="$root/apps"
installed=$BREATHER_DIR/Breather.app

fail() {
    echo "install check: $*" >&2
    exit 1
}

running() {
    tries=0
    until pgrep -f "$installed/Contents/MacOS/Breather"; do
        tries=$((tries + 1))
        [ "$tries" -le 40 ] || fail "the app does not run"
        sleep 0.5
    done
}

sh < install.sh
first=$(running)
touch "$installed/left-over"
sh < install.sh
second=$(running)

[ "$first" != "$second" ] || fail "the old app still runs"
[ ! -e "$installed/left-over" ] || fail "the old app was not replaced"
[ "$(ls -A "$BREATHER_DIR")" = Breather.app ] || fail "files were left behind"
pkill -f "$installed/Contents/MacOS/Breather"
rm -rf "$root"
echo "installing and updating work"
