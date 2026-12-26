#!/bin/bash
# Puts LinkAgent's widget into this user's KDE, or brings it up to date at once. It also puts LinkAgent into KDE's search bar.
# Remove both with: tools/widget.sh remove
set -euo pipefail
cd "$(dirname "$0")/.."
# env.sh would send it to this folder instead of the user's own.
unset XDG_DATA_HOME
id=app.linkagent.widget
gone() { [ ! -d "$HOME/.local/share/plasma/plasmoids/$1" ] || kpackagetool6 -t Plasma/Applet -r "$1"; }
if [ "${1:-}" = remove ]; then
  gone "$id"; gone app.linkagent.apps
  command rm -f "$HOME/.local/share/krunner/dbusplugins/linkagent.desktop"
  exit
fi
# The search bar (Alt+Space) finds it at the next login, or after: kquitapp6 krunner
command install -Dm644 widget/krunner/linkagent.desktop "$HOME/.local/share/krunner/dbusplugins/linkagent.desktop"
to="$HOME/.local/share/plasma/plasmoids/$id"
ui="$to/contents/ui"
if [ ! -d "$ui" ]; then
  kpackagetool6 -t Plasma/Applet -i widget
  echo 'Add it with: right-click the desktop, "Add or Manage Widgets", "LinkAgent".'
  exit
fi
# The new version goes beside the old one, and the widget changes over by itself. No restart of the desktop.
new="v$(date +%s)"
command cp -r widget/contents/ui/parts "$ui/.$new"
mv "$ui/.$new" "$ui/$new"
command cp -f widget/metadata.json "$to/metadata.json"
command cp -rf widget/contents/config "$to/contents/"
command cp -f widget/contents/ui/main.qml "$ui/main.qml"
sleep 3
for old in "$ui"/v* "$ui"/.v* "$ui/parts"; do
  if [ -d "$old" ] && [ "$old" != "$ui/$new" ]; then rm -rf "$old"; fi
done
echo "$id is up to date."
