#!/bin/bash
# Size, start time, idle memory and idle CPU. usage: measure.sh [idle seconds]
# With tools/relay-setup.sh done, this includes a live connection to a relay on this machine (without TLS).
set -euo pipefail
cd "$(dirname "$0")/.."
idle=${1:-60}
M="$PWD/.verify-measure"; rm -rf "$M"; mkdir -p "$M/data"; trap 'LINKAGENT_HOME="$M" bin/linkagent stop >/dev/null 2>&1 || true; rm -rf "$M"' EXIT
export LINKAGENT_HOME="$M"
# One (made-up) paired phone, so the network listener and the mDNS announcement are part of the idle cost.
echo '{"lan_port":0}' > "$M/data/config.json"
echo '[{"id":"000000000000","name":"measure","key":"'"$(printf '0%.0s' {1..64})"'","paired":""}]' > "$M/data/devices.json"
relay=
if [ -x relay/node_modules/.bin/wrangler ]; then
  setsid tools/relay-local.sh 8797 >/dev/null 2>&1 & relay=$!
  trap 'LINKAGENT_HOME="$M" bin/linkagent stop >/dev/null 2>&1 || true; kill -- -$relay 2>/dev/null || true; rm -rf "$M"' EXIT
  for _ in $(seq 100); do curl -fs -o /dev/null http://127.0.0.1:8797/v1/push-key && break; sleep 0.2; done
  printf '{"url":"http://127.0.0.1:8797","key":"%s"}' "$(sed -n 's/^RELAY_KEY=//p' relay/.dev.vars)" > "$M/data/relay.json"
fi
echo "binary:      $(stat -c %s bin/linkagent | awk '{printf "%.2f MB", $1/1e6}')"
t0=$(date +%s%N); bin/linkagent start >/dev/null; t1=$(date +%s%N)
[ -f bin/linkagent.apk ] && echo "app:         $(stat -c %s bin/linkagent.apk | awk '{printf "%.2f MB", $1/1e6}')"
echo "first start: $(( (t1-t0)/1000000 )) ms (creates its keys and files)"
bin/linkagent stop >/dev/null
t0=$(date +%s%N); out=$(bin/linkagent start); t1=$(date +%s%N); [[ $out == Started* ]] || { echo "$out"; exit 1; }
echo "start:       $(( (t1-t0)/1000000 )) ms until it accepts commands"
# A reminder far away and one real notification-free command, so the idle state is a used agent.
bin/linkagent remind "in 5 days" "measure" >/dev/null; bin/linkagent do "open" >/dev/null || true
if [ -n "$relay" ]; then for _ in $(seq 50); do bin/linkagent status | grep -q 'Relay: connected' && break; sleep 0.2; done; bin/linkagent status | grep Relay; cat "$M"/logs/agent.log; fi
pid=$(bin/linkagent status | sed -n 's/.*pid \([0-9]*\).*/\1/p')
snap() { awk '{print $14+$15}' "/proc/$pid/stat"; awk '/ctxt/{s+=$2} END{print s}' "/proc/$pid/status"; }
mapfile -t a < <(snap); sleep "$idle"; mapfile -t b < <(snap)
# Swapped out memory counts too: on a full laptop the resident part alone looks better than it is.
awk '/VmRSS/{r=$2} /VmHWM/{h=$2} /VmSwap/{s=$2} END{printf "memory:      %.1f MB resident, %.1f MB swapped out, %.1f MB at most", r/1024, s/1024, h/1024}' "/proc/$pid/status"
awk '/^Pss:/{printf " (%.1f MB proportional)\n", $2/1024}' "/proc/$pid/smaps_rollup"
awk '/^SwapFree/{f=$2} /^SwapTotal/{t=$2} /^MemAvailable/{a=$2} END{printf "laptop:      %.1f GB memory available, %.1f GB in swap\n", a/1048576, (t-f)/1048576}' /proc/meminfo
echo "idle ${idle}s:    $(( (b[0]-a[0])*10 )) ms CPU, $(( b[1]-a[1] )) wake-ups"
echo "disk:        $(du -sh .toolchain | cut -f1) .toolchain, $(du -sh target | cut -f1) build output, $(du -sh --exclude=.toolchain --exclude=target . | cut -f1) everything else"
