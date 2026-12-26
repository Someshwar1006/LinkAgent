#!/bin/bash
# Runs inside the private desktop: starts it, then does the steps.
ev(){ timeout 10 qdbus6 org.kde.plasmashell /PlasmaShell org.kde.PlasmaShell.evaluateScript "$1"; }
agent(){ env LINKAGENT_HOME="$R/demo" HOME="$R/demo/user" LINKAGENT_DRY_RUN=1 LINKAGENT_BUS_NAME=app.linkagent "$L/target/x86_64-unknown-linux-musl/debug/linkagent" "$@"; }
say(){ busctl --user call app.linkagent /app/linkagent app.linkagent.Agent1 Say s "$1" >/dev/null; sleep "${2:-1}"; }
shot(){ python3 "$N/shot.py" "$R/$1.png"; }
mouse(){ python3 "$N/input.py" "$@"; }
export QT_FORCE_STDERR_LOGGING=1
/usr/lib/kactivitymanagerd > "$R/act.log" 2>&1 &
sleep 1.5
plasmashell --no-respawn > "$R/shell.log" 2>&1 &
for _ in $(seq 60); do ev 'print(1)' >/dev/null 2>&1 && break; sleep 0.25; done
sleep 2
. "$R/steps.sh"
kill %1 %2 2>/dev/null; sleep 0.5
