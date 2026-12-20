#!/bin/bash
# Size, start time, idle memory and idle CPU. usage: measure.sh [idle seconds]
set -euo pipefail
cd "$(dirname "$0")/.."
idle=${1:-60}
M="$PWD/.verify-measure"; rm -rf "$M"; mkdir -p "$M/data"; trap 'LINKAGENT_HOME="$M" bin/linkagent stop >/dev/null 2>&1 || true; rm -rf "$M"' EXIT
export LINKAGENT_HOME="$M"
# One (made-up) paired phone, so the network listener and the mDNS announcement are part of the idle cost.
echo '{"lan_port":0}' > "$M/data/config.json"
echo '[{"id":"000000000000","name":"measure","key":"'"$(printf '0%.0s' {1..64})"'","paired":""}]' > "$M/data/devices.json"
echo "binary:      $(stat -c %s bin/linkagent | awk '{printf "%.2f MB", $1/1e6}')"
t0=$(date +%s%N); bin/linkagent start >/dev/null; t1=$(date +%s%N)
[ -f bin/linkagent.apk ] && echo "app:         $(stat -c %s bin/linkagent.apk | awk '{printf "%.2f MB", $1/1e6}')"
echo "start:       $(( (t1-t0)/1000000 )) ms until it accepts commands"
# A reminder far away and one real notification-free command, so the idle state is a used agent.
bin/linkagent remind "in 5 days" "measure" >/dev/null; bin/linkagent do "open" >/dev/null || true
pid=$(bin/linkagent status | sed -n 's/.*pid \([0-9]*\).*/\1/p')
snap() { awk '{print $14+$15}' "/proc/$pid/stat"; awk '/ctxt/{s+=$2} END{print s}' "/proc/$pid/status"; }
mapfile -t a < <(snap); sleep "$idle"; mapfile -t b < <(snap)
awk '/VmRSS/{printf "memory:      %.1f MB resident", $2/1024}' "/proc/$pid/status"
awk '/^Pss:/{printf " (%.1f MB proportional)\n", $2/1024}' "/proc/$pid/smaps_rollup"
echo "idle ${idle}s:    $(( (b[0]-a[0])*10 )) ms CPU, $(( b[1]-a[1] )) wake-ups"
echo "disk:        $(du -sh .toolchain | cut -f1) .toolchain, $(du -sh target | cut -f1) build output, $(du -sh --exclude=.toolchain --exclude=target . | cut -f1) everything else"
