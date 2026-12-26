#!/bin/bash
# A nested KDE Plasma session for testing the Wireless Monitor, kept apart from the real desktop:
# KWin on a virtual framebuffer with its own Wayland socket, session bus, PipeWire (WirePlumber's
# "policy" profile: no sound cards, cameras or Bluetooth), portals and permission store, all under
# `env -i` with scratch XDG dirs. A portal session here adds a virtual output to this KWin only;
# its dialogs and notifications open here, never on the real desktop.
#
#   monitor.sh start [WxH] [N]    main output size, default 1920x1200, and N outputs side by side
#   monitor.sh run <cmd> [args]   runs a command inside the session (Wayland, bus, PipeWire)
#   monitor.sh allow <app id>     pre-authorizes remote desktop for an app id (KDE's
#                                 "kde-authorized" table), so Start shows no dialog
#   monitor.sh shot <file.png>    screenshot of the whole workspace (KWin ScreenShot2)
#   monitor.sh stop               stops only the processes this session started
HERE=$(cd "$(dirname "$0")" && pwd)
STATE=${ORITHER_TESTBED:-$HOME/.cache/orither-testbed}/monitor
P=$STATE/profile; BUS=unix:path=/tmp/orither-monitor-bus
SOCKET=wayland-orither

session_env() {
  echo HOME=$P/home USER=$USER LOGNAME=$USER LANG=${LANG:-C.UTF-8} \
    PATH=$STATE/shim:/usr/local/bin:/usr/bin:/bin \
    XDG_CONFIG_HOME=$P/config XDG_DATA_HOME=$P/data XDG_CACHE_HOME=$P/cache XDG_STATE_HOME=$P/state \
    XDG_RUNTIME_DIR=$P/runtime XDG_DATA_DIRS=/usr/local/share:/usr/share XDG_CONFIG_DIRS=/etc/xdg \
    XDG_CURRENT_DESKTOP=KDE XDG_SESSION_DESKTOP=KDE XDG_SESSION_TYPE=wayland KDE_FULL_SESSION=true \
    WAYLAND_DISPLAY=$SOCKET QT_QPA_PLATFORM=wayland GDK_BACKEND=wayland \
    DBUS_SESSION_BUS_ADDRESS=$BUS DBUS_SYSTEM_BUS_ADDRESS=unix:path=/nonexistent \
    PULSE_SERVER=unix:/nonexistent ANDROID_ADB_SERVER_PORT=5040 \
    QT_LOGGING_RULES=${QT_LOGGING_RULES:-} GST_DEBUG=${GST_DEBUG:-} RUST_LOG=${RUST_LOG:-info}
}
# Every process of ours carries the scratch runtime dir or the scratch bus. KWin has file
# capabilities, so its environ is unreadable: it is found by its pid file and its socket name.
kwin_pid() { p=$(cat "$STATE/kwin.pid" 2>/dev/null); [ -n "$p" ] && [ -r /proc/$p/cmdline ] && tr '\0' ' ' < /proc/$p/cmdline 2>/dev/null | grep -q -- "--socket $SOCKET " && echo $p; }
mine() { kwin_pid; for p in $(pgrep -u "$USER"); do { tr '\0' '\n' < /proc/$p/environ; } 2>/dev/null | grep -qx "XDG_RUNTIME_DIR=$P/runtime\|DBUS_SESSION_BUS_ADDRESS=$BUS" && echo $p; done; }
in_session() { env -i $(session_env) "$@"; }

case "$1" in
start)
  size=${2:-1920x1200}; outputs=${3:-1}
  [ -n "$(mine)" ] && { echo "already running: $(mine | tr '\n' ' ')"; exit 1; }
  mkdir -p "$STATE/shim" $P/home $P/config/wireplumber $P/data $P/cache $P/state $P/runtime; chmod 700 $P/runtime
  for tool in adb pactl pkexec; do printf '#!/bin/sh\nexit 1\n' > "$STATE/shim/$tool"; chmod +x "$STATE/shim/$tool"; done
  # Quiet, no lock screen, no effects that slow screenshots.
  printf '[Wayland]\nInputMethod=\n[Plugins]\nblurEnabled=false\n' > $P/config/kwinrc
  printf '[Daemon]\nAutolock=false\nLockOnResume=false\n' > $P/config/kscreenlockerrc
  # The box ticked beforehand, so that the stand-in links by itself.
  client=$P/config/dev.orither.desktop/whatsapp-client.json; mkdir -p "$(dirname $client)"
  [ -e $client ] || echo '{"mode":"native","understood":true}' > $client
  # The portal's host registry accepts an app id only with a desktop file of that name,
  # and GLib drops desktop files whose Exec is not on PATH.
  mkdir -p $P/data/applications
  printf '[Desktop Entry]\nType=Application\nName=Orither\nExec=true\nIcon=orither\n' \
    > $P/data/applications/dev.orither.desktop.desktop
  rm -f /tmp/orither-monitor-bus
  setsid env -i $(session_env) dbus-daemon --session --address=$BUS --nofork --nopidfile > "$STATE/dbus.log" 2>&1 < /dev/null &
  sleep 0.5
  setsid env -i $(session_env) pipewire > "$STATE/pipewire.log" 2>&1 < /dev/null &
  sleep 0.5
  setsid env -i $(session_env) wireplumber --profile policy > "$STATE/wireplumber.log" 2>&1 < /dev/null &
  setsid env -i $(session_env) QT_FORCE_STDERR_LOGGING=1 KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1 \
    kwin_wayland --virtual --width "${size%x*}" --height "${size#*x}" --output-count "$outputs" --socket $SOCKET --no-lockscreen --no-global-shortcuts \
    > "$STATE/kwin.log" 2>&1 < /dev/null & echo $! > "$STATE/kwin.pid"
  for _ in $(seq 50); do [ -S $P/runtime/$SOCKET ] && break; sleep 0.2; done
  [ -S $P/runtime/$SOCKET ] || { echo "KWin did not start, see $STATE/kwin.log"; exit 1; }
  # Portals are D-Bus activated, inheriting the bus's environment; start them now to see errors early.
  in_session gdbus call --session -d org.freedesktop.portal.Desktop -o /org/freedesktop/portal/desktop \
    -m org.freedesktop.DBus.Properties.Get org.freedesktop.portal.ScreenCast version > /dev/null
  echo "running; logs in $STATE"
  ;;
run) shift; in_session ORITHER_KWIN_PID=$(kwin_pid) "$@" ;;
allow)
  in_session gdbus call --session -d org.freedesktop.impl.portal.PermissionStore \
    -o /org/freedesktop/impl/portal/PermissionStore -m org.freedesktop.impl.portal.PermissionStore.SetPermission \
    kde-authorized true remote-desktop "$2" "['yes']"
  ;;
shot)
  in_session python3 -I - "$2" <<'PY'
import os, sys, gi
gi.require_version("Gio", "2.0"); gi.require_version("GdkPixbuf", "2.0")
from gi.repository import Gio, GLib, GdkPixbuf
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
r, w = os.pipe()
fds = Gio.UnixFDList.new(); fds.append(w); os.close(w)
res, _ = bus.call_with_unix_fd_list_sync("org.kde.KWin", "/org/kde/KWin/ScreenShot2", "org.kde.KWin.ScreenShot2",
    "CaptureWorkspace", GLib.Variant("(a{sv}h)", ({"include-cursor": GLib.Variant("b", True)}, 0)),
    GLib.VariantType("(a{sv})"), Gio.DBusCallFlags.NONE, 10000, fds)
fds = None
meta = res.unpack()[0]
data = b""
while chunk := os.read(r, 1 << 20): data += chunk
w_, h_, stride = meta["width"], meta["height"], meta["stride"]
# To RGBA. QImage's ARGB32 and RGB32 are BGRA in memory; newer KWins send RGBX8888 (16) and the like.
px = bytearray(data[: stride * h_])
if meta["format"] < 16: px[0::4], px[2::4] = px[2::4], px[0::4]
px[3::4] = b"\xff" * (len(px) // 4)
GdkPixbuf.Pixbuf.new_from_bytes(GLib.Bytes.new(bytes(px)), GdkPixbuf.Colorspace.RGB, True, 8, w_, h_, stride).savev(sys.argv[1], "png", [], [])
print(f"{w_}x{h_} -> {sys.argv[1]}")
PY
  ;;
stop)
  left=$(mine); [ -n "$left" ] && kill -TERM $left 2>/dev/null; sleep 2
  left=$(mine); [ -n "$left" ] && kill -KILL $left 2>/dev/null
  mountpoint -q $P/runtime/doc && fusermount3 -u $P/runtime/doc
  rm -f /tmp/orither-monitor-bus "$STATE/kwin.pid"
  ;;
*) sed -n '2,13p' "$0"; exit 1 ;;
esac
