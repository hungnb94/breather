#!/bin/sh
# Installs the latest Breather and opens it. Run it again to update.
#   BREATHER_DIR       folder of the app, by default /Applications, or
#                      ~/Applications for a user who may not change that one
#   BREATHER_RELEASES  address of the releases, by default those on GitHub
set -eu

releases=${BREATHER_RELEASES:-https://github.com/hungnb94/breather/releases}
app=Breather.app
bundle_id=io.github.hungnb94.breather
minimum_macos=26

fail() {
    echo "Breather install: $*" >&2
    exit 1
}

check_system() {
    [ "$(uname -s)" = Darwin ] || fail "Breather runs only on macOS"
    version=$(sw_vers -productVersion)
    [ "${version%%.*}" -ge "$minimum_macos" ] ||
        fail "Breather needs macOS $minimum_macos or later, this Mac has $version"
}

choose_folder() {
    if [ -n "${BREATHER_DIR:-}" ]; then
        echo "$BREATHER_DIR"
    elif [ -w /Applications ]; then
        echo /Applications
    else
        echo "$HOME/Applications"
    fi
}

# Sends `terminate` or `forceTerminate` to the running app, and prints how many
# copies were running. The first asks it to quit, as its menu does, so that it
# saves its data.
send_to_app() {
    osascript -l JavaScript - "$bundle_id" "$1" <<'JS'
ObjC.import("AppKit");
function run([id, message]) {
    const apps = $.NSRunningApplication.runningApplicationsWithBundleIdentifier(id);
    for (let i = 0; i < apps.count; i++) apps.objectAtIndex(i)[message];
    return String(apps.count);
}
JS
}

# Whether the app is gone within about 10 seconds.
quits_after() {
    tries=0
    while [ "$(send_to_app "$1")" != 0 ]; do
        tries=$((tries + 1))
        [ "$tries" -le 20 ] || return 1
        sleep 0.5
    done
}

quit_app() {
    quits_after terminate && return
    echo "Breather does not answer, so it is stopped."
    quits_after forceTerminate || fail "Breather is still running. Quit it and try again"
}

clean_up() {
    hdiutil detach -quiet "$work/volume" 2>/dev/null || true
    # Only when putting the new app in place was cut off.
    if [ -d "$work/old.app" ] && [ ! -d "$folder/$app" ]; then
        mv "$work/old.app" "$folder/$app"
    fi
    rm -rf "$work"
}

main() {
    check_system
    folder=$(choose_folder)
    mkdir -p "$folder" || fail "cannot create $folder"

    # Next to the app, so that the final mv replaces it in one step.
    work=$(mktemp -d "$folder/.breather.XXXXXX") || fail "cannot write to $folder"
    trap clean_up EXIT
    trap 'exit 1' HUP INT TERM

    echo "Downloading Breather..."
    curl -fL --progress-bar -o "$work/Breather.dmg" "$releases/latest/download/Breather.dmg" ||
        fail "cannot download $releases/latest/download/Breather.dmg"
    mkdir "$work/volume"
    hdiutil attach -quiet -readonly -nobrowse -mountpoint "$work/volume" "$work/Breather.dmg" ||
        fail "cannot open the download"
    ditto "$work/volume/$app" "$work/new.app" || fail "cannot copy the app to $folder"
    codesign --verify --strict "$work/new.app" || fail "the download is damaged"

    quit_app
    if [ -d "$folder/$app" ]; then
        mv "$folder/$app" "$work/old.app" || fail "cannot replace $folder/$app"
    fi
    mv "$work/new.app" "$folder/$app" || fail "cannot write $folder/$app"

    installed=$(plutil -extract CFBundleShortVersionString raw "$folder/$app/Contents/Info.plist")
    echo "Installed Breather $installed in $folder. Your settings are kept."
    open "$folder/$app" || fail "cannot open $folder/$app"
}

# Last, so that a script cut off while downloading runs nothing.
main
