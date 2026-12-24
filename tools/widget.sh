#!/bin/bash
# Puts the chat widget into this user's KDE (or brings it up to date). Remove it with: tools/widget.sh remove
set -euo pipefail
cd "$(dirname "$0")/.."
# env.sh would send it to this folder instead of the user's own.
unset XDG_DATA_HOME
if [ "${1:-}" = remove ]; then exec kpackagetool6 -t Plasma/Applet -r app.linkagent.chat; fi
kpackagetool6 -t Plasma/Applet -u widget 2>/dev/null || kpackagetool6 -t Plasma/Applet -i widget
echo "Add it with: right-click the desktop, \"Add or Manage Widgets\", LinkAgent chat."
echo "If it was already there, it changes after the next login."
