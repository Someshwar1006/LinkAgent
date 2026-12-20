#!/bin/bash
# Downloads Java, Gradle, the Android SDK and NDK into .toolchain/ (about 5 GB on disk). Safe to run again.
# Accepts Google's Android SDK licence: https://developer.android.com/studio/terms
# "android-setup.sh emulator" adds a virtual Android 12 phone with Play Services (about 5 GB more on disk).
# To free the space: rm -rf .toolchain/{jdk,gradle*,android-*}  (pairing on the phone is not affected)
set -euo pipefail
cd "$(dirname "$0")/.."
. ./env.sh
TC="$PWD/.toolchain"
get() { # url, sha (1 or 256), file
  curl -fsSL --proto '=https' --retry 3 -o "$3" "$1"
  local tool=sha256sum; [ ${#2} = 40 ] && tool=sha1sum
  echo "$2  $3" | $tool -c --quiet
}
jdk() {
  [ -x "$TC/jdk/bin/java" ] && return
  get "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2/OpenJDK21U-jdk_x64_linux_hotspot_21.0.13.1_2.tar.gz" \
    bb8a93f9ae6e7a693b2b721e85dbeff26ae1a77447985a8d7afcdd9c7cf6222e "$TMPDIR/jdk.tgz"
  mkdir -p "$TC/jdk.new"; tar xzf "$TMPDIR/jdk.tgz" -C "$TC/jdk.new" --strip-components=1
  mv "$TC/jdk.new" "$TC/jdk"; rm -f "$TMPDIR/jdk.tgz"
}
gradle_() {
  [ -x "$TC/gradle-dist/bin/gradle" ] && return
  get https://services.gradle.org/distributions/gradle-9.9.4-bin.zip \
    b2e9488498a2495d12f499d55c9a16fc48b1961ef051d384e13276e333de9f9b "$TMPDIR/gradle.zip"
  mkdir -p "$TMPDIR/gr"; unzip -q "$TMPDIR/gradle.zip" -d "$TMPDIR/gr"
  mv "$TMPDIR"/gr/gradle-* "$TC/gradle-dist"; rm -rf "$TMPDIR/gr" "$TMPDIR/gradle.zip"
}
cmdline() {
  [ -x "$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager" ] && return
  get https://dl.google.com/android/repository/commandlinetools-linux-17093898_latest.zip \
    004febf4fc1c08a429c3a8bb9811ce5b48c69652 "$TMPDIR/cl.zip"
  mkdir -p "$TMPDIR/cl" "$ANDROID_HOME/cmdline-tools"; unzip -q "$TMPDIR/cl.zip" -d "$TMPDIR/cl"
  mv "$TMPDIR/cl/cmdline-tools" "$ANDROID_HOME/cmdline-tools/latest"; rm -rf "$TMPDIR/cl" "$TMPDIR/cl.zip"
}
jdk & a=$!; gradle_ & b=$!; cmdline & c=$!
wait $a; wait $b; wait $c
sdk="$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager"
[ "${1:-}" = list ] && { "$sdk" --list 2>/dev/null; exit; }
# Answers the licence question of exactly these packages (android-sdk-license), no other.
pk=(platform-tools platforms/android-36 build-tools/36.0.0 ndk/28.2.13676358)
[ "${1:-}" = emulator ] && pk+=(emulator system-images/android-31/google_apis/x86_64)
(yes || true) | "$sdk" "${pk[@]}" | tail -3
"$CARGO_HOME/bin/rustup" target add aarch64-linux-android
du -sh "$TC"/*
