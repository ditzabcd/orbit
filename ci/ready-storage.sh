#!/bin/sh
set -eu

# Shared storage can still be mounting when the emulator reports boot completion.
timeout 45s adb -e shell -T '
    for attempt in 1 2 3 4 5 6 7 8 9 10; do
        if probe=$(mktemp /sdcard/Download/.orbit-ready-XXXXXX); then
            rm "$probe" || exit 1
            exit 0
        fi
        sleep 2
    done
    echo "Emulator storage is not writable at /sdcard/Download" >&2
    exit 1
'
