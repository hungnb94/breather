#!/bin/sh
# Checks that install.sh installs and opens the app, and that running it again
# updates it, also when the app hangs. It starts Breather and quits a running one, so it is for CI.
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

# Installs again and checks that a new app runs in place of the old one.
update() {
    old=$(running)
    touch "$installed/left-over"
    sh < install.sh | tee "$root/output"
    new=$(running)
    [ "$old" != "$new" ] || fail "the old app still runs"
    [ ! -e "$installed/left-over" ] || fail "the old app was not replaced"
    [ "$(ls -A "$BREATHER_DIR")" = Breather.app ] || fail "files were left behind"
}

sh < install.sh
running
# A moment to finish its launch, so that it can quit by itself.
sleep 5
update
! grep -q "does not answer" "$root/output" || fail "the app did not quit by itself"

kill -STOP "$(running)"
update
grep -q "does not answer" "$root/output" || fail "the hung app was not noticed"

pkill -f "$installed/Contents/MacOS/Breather"
rm -rf "$root"
echo "installing and updating work"
