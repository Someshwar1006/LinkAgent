#!/bin/bash
# desktop.sh [steps file]   Tries the widget on a private, invisible KDE desktop with its own bus, settings and folders.
# The agent there only pretends. Pictures and logs are in .toolchain/dev-out/desktop/. Needs Plasma 6, python-dbus and Pillow.
# Another screen: W=1366 H=768 SC=0.7 desktop.sh
L=$(cd "$(dirname "$(readlink -f "$0")")/../.." && pwd); N=$L/tools/dev/desktop; R=$L/.toolchain/dev-out/desktop
steps=${1:-$N/steps-card.sh}
rm -rf "$R"; mkdir -p "$R"/{cache,state,config,home/Desktop,services,demo/data,demo/user/Downloads} "$R/data/plasma/plasmoids"
# A socket's path may not be long.
RT=$(mktemp -d /tmp/la-desktop.XXXXXX); trap 'rm -rf "$RT"' EXIT
cp "$N"/config/* "$R/config/"; cp -r "$L/widget" "$R/data/plasma/plasmoids/app.linkagent.widget"; cp "$steps" "$R/steps.sh"
echo '{"lan_port":0}' > "$R/demo/data/config.json"
printf '[D-BUS Service]\nName=org.kde.ActivityManager\nExec=/usr/lib/kactivitymanagerd\n' > "$R/services/org.kde.ActivityManager.service"
cat > "$R/bus.conf" <<X
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig><type>session</type><keep_umask/><listen>unix:tmpdir=/tmp</listen><auth>EXTERNAL</auth>
<servicedir>$R/services</servicedir>
<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>
X
export XDG_RUNTIME_DIR=$RT XDG_CONFIG_HOME=$R/config XDG_DATA_HOME=$R/data XDG_CACHE_HOME=$R/cache XDG_STATE_HOME=$R/state HOME=$R/home
export KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1 KWIN_WAYLAND_NO_PERMISSION_CHECKS=1 LIBGL_ALWAYS_SOFTWARE=1 KDE_FULL_SESSION=true XDG_CURRENT_DESKTOP=KDE N R L
unset WAYLAND_DISPLAY DISPLAY DBUS_SESSION_BUS_ADDRESS XAUTHORITY WAYLAND_SOCKET QT_QPA_PLATFORM
timeout -k 3 "${T:-55}" dbus-run-session --config-file="$R/bus.conf" -- kwin_wayland --virtual --width "${W:-1952}" --height "${H:-1098}" --scale "${SC:-1}" --no-lockscreen --socket wayland-la --exit-with-session "$N/inner.sh" > "$R/kwin.log" 2>&1
grep -E "\.qml:" "$R/shell.log" | grep -i linkagent | sort | uniq -c | head; ls "$R"/*.png
