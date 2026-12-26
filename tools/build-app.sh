#!/bin/bash
# Builds the Android app into bin/linkagent.apk. First run needs tools/android-setup.sh.
# EMULATOR=1 also includes the x86_64 library for the virtual phone.
set -euo pipefail
cd "$(dirname "$0")/.."
. ./env.sh
clang="$(echo "$ANDROID_HOME"/ndk/*/toolchains/llvm/prebuilt/linux-x86_64/bin)"
tools/changelog.py
libs=android/app/src/main/jniLibs; rm -rf "$libs"
native() { # rust target, Android name
  local var; var=$(echo "CARGO_TARGET_${1}_LINKER" | tr a-z- A-Z_)
  env "$var=$clang/${1}30-clang" cargo build --release --locked --target "$1" -p linkagent-phone
  mkdir -p "$libs/$2"; cp "target/$1/release/liblinkagent.so" "$libs/$2/"
}
native aarch64-linux-android arm64-v8a
if [ "${EMULATOR:-}" = 1 ]; then native x86_64-linux-android x86_64; fi
# The app is signed with a key made here. Keep keys/: updates must be signed with the same one.
if [ ! -f keys/android.keystore ]; then
  (umask 077; mkdir -p keys; pw=$(od -An -N24 -tx1 /dev/urandom | tr -d ' \n'); echo "password=$pw" > keys/android.properties
   PW=$pw keytool -genkeypair -keystore keys/android.keystore -alias linkagent -keyalg RSA -keysize 3072 -validity 20000 \
     -dname CN=LinkAgent -storepass:env PW -keypass:env PW 2>/dev/null)
fi
(cd android && JAVA_TOOL_OPTIONS="-Duser.home=$LINKAGENT_ROOT/.toolchain/android-user -Djava.io.tmpdir=$TMPDIR" \
  "$LINKAGENT_ROOT/.toolchain/gradle-dist/bin/gradle" --console=plain -q :app:assembleRelease)
mkdir -p bin; cp android/app/build/outputs/apk/release/app-release.apk bin/linkagent.apk
# The laptop offers this one to phones that have an older version.
sed -n 's/.*versionCode = \([0-9]*\).*/\1/p' android/app/build.gradle.kts > bin/linkagent.apk.version
ls -l bin/linkagent.apk
