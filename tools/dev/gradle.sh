#!/bin/bash
# gradle.sh task...   Runs Gradle for the app. Everything it says is in .toolchain/dev-out/gradle.log.
cd "$(dirname "$(readlink -f "$0")")/../.." && . ./env.sh || exit 1
L=$PWD/.toolchain/dev-out/gradle.log; mkdir -p "$(dirname "$L")"; cd android || exit 1
JAVA_TOOL_OPTIONS="-Duser.home=$LINKAGENT_ROOT/.toolchain/android-user -Djava.io.tmpdir=$TMPDIR" "$LINKAGENT_ROOT/.toolchain/gradle-dist/bin/gradle" --console=plain "$@" > "$L" 2>&1
r=$?; grep -E "^e: |error:|FAILED|What went wrong|BUILD|Could not" -A3 "$L" | head -90; exit $r
