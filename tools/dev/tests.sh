#!/bin/bash
# Builds all laptop tests, then runs the test programs side by side. tests.sh [name...] runs only those.
# What each one said is in .toolchain/dev-out/tests/.
cd "$(dirname "$(readlink -f "$0")")/../.." && . ./env.sh || exit 1
export CC_x86_64_unknown_linux_musl=cc
O=$PWD/.toolchain/dev-out/tests; rm -rf "$O"; mkdir -p "$O"
nice cargo test ${OFFLINE:+--offline} --target x86_64-unknown-linux-musl -p linkagent -p linkagent-core -p linkagent-phone --no-run 2> "$O/build.log" || { grep -E "^(error|warning)" -A8 "$O/build.log" | head -60; exit 1; }
grep -oE "\(target/[^)]+\)" "$O/build.log" | tr -d '()' | sort -u > "$O/all"
while read -r b; do n=$(basename "$b" | sed 's/-[0-9a-f]*$//'); [ $# -gt 0 ] && [[ " $* " != *" $n "* ]] && continue; echo "$b $n"; done < "$O/all" > "$O/list"
run() { d=agent; case "$1" in *linkagent_core*|*/core/*) d=core;; *linkagent_phone*) d=phone;; esac; (cd $d && "../$1" > "$O/$2-$(basename "$1").out" 2>&1; echo "$2 exit $?"); }
export -f run; export O
xargs -P 6 -L 1 bash -c 'run "$0" "$1"' < "$O/list" > "$O/exits"
grep -hE "^test result|FAILED|panicked" "$O"/*.out | grep -vE "^test result: ok. 0 passed" | sort | uniq -c
grep -v "exit 0" "$O/exits"
awk '/^test result/ {p+=$4; f+=$6; i+=$8} END {print "TOTAL", p, "passed,", f, "failed,", i, "ignored"; exit f>0}' "$O"/*.out
