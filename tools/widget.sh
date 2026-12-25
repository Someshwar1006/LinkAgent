#!/bin/bash
# Puts LinkAgent's two widgets into this user's KDE, or brings them up to date at once: the conversation and the phone's apps.
# It also puts LinkAgent into KDE's search bar.
# Remove them with: tools/widget.sh remove
set -euo pipefail
cd "$(dirname "$0")/.."
# env.sh would send it to this folder instead of the user's own.
unset XDG_DATA_HOME
all=(app.linkagent.widget:widget app.linkagent.apps:widget-apps)
if [ "${1:-}" = remove ]; then
  for w in "${all[@]}"; do kpackagetool6 -t Plasma/Applet -r "${w%%:*}" || true; done
  command rm -f "$HOME/.local/share/krunner/dbusplugins/linkagent.desktop"
  exit
fi
# The search bar (Alt+Space) finds it at the next login, or after: kquitapp6 krunner
command install -Dm644 widget/krunner/linkagent.desktop "$HOME/.local/share/krunner/dbusplugins/linkagent.desktop"
for w in "${all[@]}"; do
  id=${w%%:*} from=${w##*:}
  to="$HOME/.local/share/plasma/plasmoids/$id"
  ui="$to/contents/ui"
  # The new version goes beside the old one, and the widget changes over by itself. No restart of the desktop.
  new="v$(date +%s)"
  if [ ! -d "$ui" ]; then
    pack=$(mktemp -d "${TMPDIR:-/tmp}/linkagent-widget.XXXXXX")
    command cp -r "$from/." "$pack/"
    [ -d "$pack/contents/ui/parts" ] || command cp -r widget/contents/ui/parts "$pack/contents/ui/parts"
    kpackagetool6 -t Plasma/Applet -i "$pack"
    rm -rf "$pack"
    echo "Add it with: right-click the desktop, \"Add or Manage Widgets\", \"$(sed -n 's/.*"Name": "\(.*\)",.*/\1/p' "$from/metadata.json")\"."
    continue
  fi
  command cp -r widget/contents/ui/parts "$ui/.$new"
  mv "$ui/.$new" "$ui/$new"
  command cp -f "$from/metadata.json" "$to/metadata.json"
  command cp -rf "$from/contents/config" "$to/contents/"
  command cp -f "$from/contents/ui/main.qml" "$ui/main.qml"
  sleep 3
  for old in "$ui"/v* "$ui"/.v* "$ui/parts"; do
    if [ -d "$old" ] && [ "$old" != "$ui/$new" ]; then rm -rf "$old"; fi
  done
  echo "$id is up to date."
done
