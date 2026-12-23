#!/bin/bash
# Proves that the agent creates or changes nothing outside this folder.
#
# Browsers and the desktop write to $HOME all the time, so comparing it before and after
# cannot say who did it. Instead the agent runs with a private writable layer over
# $HOME and the temp folders (everything else is read-only). Whatever it writes outside
# the project lands in that layer, where it is listed and fails the check.
set -uo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD
command -v bwrap >/dev/null || { echo "needs bubblewrap (bwrap)"; exit 2; }
[ -x bin/linkagent ] || { echo "build first: tools/build.sh"; exit 2; }
V="$ROOT/.verify"
clean() { chmod -R u+rwx "$V" 2>/dev/null; rm -rf "$V"; }
clean; mkdir -p "$V"; trap clean EXIT

# The agent must also work from a copy in another, deeply nested place.
COPY="$V/copy/a-folder-with a space/and-a-path-longer-than-a-unix-socket-address-may-be"
mkdir -p "$COPY/bin"; cp bin/linkagent "$COPY/bin/"; cp -P linkagent "$COPY/"

dirs=("$HOME" /tmp /var/tmp /dev/shm)
# The kernel puts no layer over a folder in which other programs have mounted something. Such a folder is shown empty
# instead, which catches a write just as well.
mkdir "$V/empty"; declare -A src
for d in "${dirs[@]}"; do
  if findmnt -rno TARGET | grep -q "^$d/"; then src[$d]="$V/empty"; echo "Note: other programs have mounts in $d, so the agent sees it empty"; else src[$d]=$d; fi
done
boxed() { # layer-name, command...
  local layer="$V/layer-$1" args=(--ro-bind / / --dev-bind /dev /dev --proc /proc) d n; shift
  for d in "${dirs[@]}"; do
    n=${d//\//_}; mkdir -p "$layer/up/$n" "$layer/work/$n"
    args+=(--overlay-src "${src[$d]}" --overlay "$layer/up/$n" "$layer/work/$n" "$d")
  done
  bwrap "${args[@]}" --bind "$ROOT" "$ROOT" --die-with-parent --chdir "$ROOT" "$@"
}
written() { find "$V/layer-$1/up" -mindepth 2 -printf '%P\n'; }

echo "Control: a deliberate write must be caught"
boxed control sh -c 'echo x > "$HOME/.linkagent-canary"; echo x > /tmp/linkagent-canary' || { echo "  FAIL  sandbox did not start"; exit 1; }
[ "$(written control | grep -c canary)" = 2 ] || { echo "  FAIL  canary not detected"; exit 1; }
echo "  ok    caught"

touch "$V/before"
echo "Smoke test"
# env -u: run as you would, without the build environment
boxed agent env -u TMPDIR -u XDG_CONFIG_HOME -u XDG_DATA_HOME -u XDG_CACHE_HOME tools/smoke.sh "$COPY" || { echo "SMOKE TEST FAILED"; exit 1; }

left=$(written agent)
[ -z "$left" ] || { echo "FAIL: the agent wrote outside its folder:"; echo "$left"; exit 1; }
# Second opinion on the real disk: nothing new there carries the project's name.
real=$(find "$HOME" /tmp /var/tmp /dev/shm -xdev -newer "$V/before" -iname '*linkagent*' -not -path "$HOME/.claude/*" -not -path "$ROOT/*" 2>/dev/null)
[ -z "$real" ] || { echo "FAIL: new files on the real disk:"; echo "$real"; exit 1; }
echo "PASS: nothing created or changed outside the folder"
