#!/bin/bash
# Makes what other people download, in dist/: the phone app, and the folder for the laptop with both programs in it.
# It builds a fresh copy of the last commit, so nothing of this folder that is not in git gets in, and no paths of this computer.
# The app is signed with keys/, as every version before it.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")/.."
L=$PWD
[ -z "$(git status --porcelain)" ] || { echo "Commit first: a release is made from the last commit." >&2; exit 1; }
[ -f keys/android.keystore ] || { echo "keys/ is missing. A new key could never update the apps that are out there." >&2; exit 1; }
v=$(sed -n 's/.*versionName = "\(.*\)".*/\1/p' android/app/build.gradle.kts)
W=$(mktemp -d "${RELEASE_TMP:-$HOME/.cache}/linkagent-release.XXXXXX"); trap 'rm -rf "$W"' EXIT
git clone -q --no-hardlinks . "$W/LinkAgent"
cd "$W/LinkAgent"
ln -s "$L/.toolchain" .toolchain; ln -s "$L/keys" keys; [ ! -f "$L/android/local.properties" ] || cp "$L/android/local.properties" android/
export RUSTFLAGS="--remap-path-prefix=$W/LinkAgent=LinkAgent --remap-path-prefix=$L=LinkAgent --remap-path-prefix=$HOME=home"
export CFLAGS="-ffile-prefix-map=$W/LinkAgent=LinkAgent -ffile-prefix-map=$L=LinkAgent"
tools/build.sh; tools/build-app.sh
# Nobody needs to know where this was built.
mkdir "$W/look"; (cd "$W/look"; unzip -q "$W/LinkAgent/bin/linkagent.apk"); cp bin/linkagent "$W/look/"
if grep -rlaF -e "$HOME/" -e "$L" "$W/look"; then echo "These still name a folder of this computer." >&2; exit 1; fi
# The licences of everything that is built in.
. ./env.sh
cargo metadata --offline --format-version 1 | python3 -I -c '
import json, os, sys
for p in sorted(json.load(sys.stdin)["packages"], key=lambda p: p["name"]):
    if not p["source"]: continue
    d = os.path.dirname(p["manifest_path"])
    print("=" * 70 + "\n%s %s, %s\n%s\n" % (p["name"], p["version"], p["license"] or "see below", p["repository"] or ""))
    for f in sorted(os.listdir(d)):
        if f.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE")) and os.path.isfile(os.path.join(d, f)):
            print(open(os.path.join(d, f), errors="replace").read())
' > "$W/licences.txt"
N=LinkAgent-$v; mkdir -p "$W/out/$N" "$L/dist"
git archive HEAD | tar x -C "$W/out/$N"
mkdir -p "$W/out/$N/bin"; cp bin/linkagent bin/linkagent.apk bin/linkagent.apk.version "$W/out/$N/bin/"
cp "$W/licences.txt" "$W/out/$N/docs/licenses/built-in.txt"
tar czf "$L/dist/$N-linux-x86_64.tar.gz" --owner=0 --group=0 --numeric-owner -C "$W/out" "$N"
cp bin/linkagent.apk "$L/dist/$N.apk"
# The news of this version, for the text of the release.
awk '/^## /{n++} n==1' CHANGELOG.md > "$L/dist/news.md"
cd "$L/dist"; sha256sum "$N-linux-x86_64.tar.gz" "$N.apk" > "$N.sha256"; ls -l
