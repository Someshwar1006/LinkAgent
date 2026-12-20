#!/bin/bash
# Drives a throwaway copy of the agent through its main features in dry-run mode.
# usage: smoke.sh <folder containing ./linkagent>
set -uo pipefail
cd "$1"
export LINKAGENT_DRY_RUN=1
unset LINKAGENT_HOME
mkdir -p data; echo '{"lan_port":0}' > data/config.json  # any free port, so a real agent is not disturbed
fail=0
trap './linkagent stop >/dev/null 2>&1' EXIT
check() { # name, expected text, command...
  local name=$1 want=$2 out; shift 2
  out=$("$@" 2>&1)
  if [[ $out == *"$want"* ]]; then echo "  ok    $name"; else echo "  FAIL  $name: $out"; fail=1; fi
}
# Returns as soon as the line appears. Not a pipe: pipefail would report tail's timeout instead.
wait_log() { grep -qm1 "$1" < <(timeout 10 tail -n +1 -f logs/actions.jsonl 2>/dev/null); }

check "start"              "Started"          ./linkagent start
check "start twice"        "Already running"  ./linkagent start
check "status"             "Running"          ./linkagent status
check "open an app"        "[dry run] open"   ./linkagent do "open $(basename "$(command -v firefox konsole | head -1)")"
check "volume"             "volume 0.40"      ./linkagent do "volume 40"
check "lock"               "[dry run] lock"   ./linkagent do "lock my screen"
check "unknown is refused" "don't know"       ./linkagent do "organise my downloads folder"
check "reminder"           "Reminder set"     ./linkagent remind "in 1 second" "smoke-now"
if wait_log '"result":"fired"'; then echo "  ok    reminder fires"; else echo "  FAIL  reminder did not fire"; fail=1; fi
check "recurring"          "every weekday"    ./linkagent do "remind me every weekday 8am to smoke-later"
check "pairing code"       "LINKAGENT:1:"     timeout 2 ./linkagent pair --text
check "door opens for it"  "listening"        ./linkagent status
check "no phone yet"       "No phone"         ./linkagent devices
check "stop"               "Stopped"          ./linkagent stop
check "set while stopped"  "not running"      ./linkagent remind "in 1 second" "smoke-missed"
check "kept after restart" "Started"          ./linkagent start
if wait_log 'missed, shown late\|"result":"fired".*smoke-missed\|smoke-missed.*"result":"fired"'; then echo "  ok    rings after a restart"; else echo "  FAIL  reminder lost over restart"; fail=1; fi
check "list"               "smoke-later"      ./linkagent reminders
check "cancel"             "Cancelled"        ./linkagent cancel smoke-later
check "log is written"     "smoke-now"        ./linkagent logs 50
exit $fail
