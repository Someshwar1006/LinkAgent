#!/bin/bash
# Puts the LinkAgent widget into this user's KDE, or brings it up to date at once. Remove it with: tools/widget.sh remove
set -euo pipefail
cd "$(dirname "$0")/.."
# env.sh would send it to this folder instead of the user's own.
unset XDG_DATA_HOME
id=app.linkagent.widget
ui="$HOME/.local/share/plasma/plasmoids/$id/contents/ui"
if [ "${1:-}" = remove ]; then exec kpackagetool6 -t Plasma/Applet -r $id; fi
if [ ! -d "$ui" ]; then
  kpackagetool6 -t Plasma/Applet -i widget
  echo 'Add it with: right-click the desktop, "Add or Manage Widgets", LinkAgent.'
  exit
fi
# The new version goes beside the old one, and the widget changes over by itself. No restart of the desktop.
new="v$(date +%s)"
command cp -r widget/contents/ui/parts "$ui/.$new"
mv "$ui/.$new" "$ui/$new"
command cp -f widget/metadata.json "$ui/../../metadata.json"
command cp -rf widget/contents/config "$ui/.."
command cp -f widget/contents/ui/main.qml "$ui/main.qml"
sleep 3
for old in "$ui"/v* "$ui"/.v* "$ui/parts"; do
  if [ -d "$old" ] && [ "$old" != "$ui/$new" ]; then rm -rf "$old"; fi
done
echo "The widget is up to date."
