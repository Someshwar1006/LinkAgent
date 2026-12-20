#!/bin/bash
# adb from .toolchain, keeping its key and state inside the folder instead of ~/.android.
cd "$(dirname "$0")/.." && . ./env.sh
mkdir -p "$ANDROID_USER_HOME"
cd "$OLDPWD" 2>/dev/null
HOME="$ANDROID_USER_HOME" exec "$ANDROID_HOME/platform-tools/adb" "$@"
