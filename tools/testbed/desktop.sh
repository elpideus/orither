#!/bin/bash
# A Linux desktop session for testing Orither, kept apart from the real one: its own X server (:96),
# session bus and profile, PipeWire, BlueZ and pkexec cut off, and adb on the test phone's server
# only (android.sh), which takes no USB phone. A second Orither would otherwise take the first one's
# phone devices away. Under bubblewrap it sees no camera (the real Orither's virtual one is found by
# name), cannot make a touchpad on the real desktop (/dev/uinput) and cannot open Bluetooth sockets.
# It finds none of WhatsApp's servers either: Orither's WhatsApp is tried with its stand-in. For a try on a
# real account, which only the account's owner can allow, ORITHER_TESTBED_WHATSAPP names a list of chats and
# ORITHER_TESTBED_WHATSAPP_HELPER a debug orither-whatsapp: then that helper alone finds them, with its guard on,
# and sends to no other chat. An empty list sends nothing. whatsapp.py tells the copy what to do.
#
#   desktop.sh start <orither binary or AppImage> [args]
#   desktop.sh mcp <orither binary or AppImage>   its MCP server, as an AI tool starts it, for this session's Orither
#   desktop.sh click <x> <y>     clicks in the session (XTEST)
#   desktop.sh type <text> | key <keys>   types into it, with xdotool (key ctrl+v)
#   desktop.sh shot <file.png>
#   desktop.sh notes             the notifications shown, one JSON line each (notifyd.py)
#   desktop.sh note-click <id> [button]   clicks one, or presses its button
#   desktop.sh stop
# ORITHER_TESTBED moves the state folder; ORITHER_TESTBED_DISPLAY=97 uses :97 and a bus of its own beside another session.
# ORITHER_TESTBED_ADB_PORT (or ANDROID_ADB_SERVER_PORT, default 5040) names the adb server, as for android.sh.
# ORITHER_TESTBED_NAME=work gives the copy another computer's name, to tell two of them apart on the phone.
HERE=$(cd "$(dirname "$0")" && pwd)
STATE=${ORITHER_TESTBED:-$HOME/.cache/orither-testbed}/desktop
D=${ORITHER_TESTBED_DISPLAY:-96}
P=$STATE/profile; BUS=unix:path=/tmp/orither-testbed-bus${ORITHER_TESTBED_DISPLAY:+-$D}
ADB_PORT=${ORITHER_TESTBED_ADB_PORT:-${ANDROID_ADB_SERVER_PORT:-5040}}
[ "$ADB_PORT" != 5037 ] || { echo "port 5037 is the real adb server, which holds real phones: pick another" >&2; exit 1; }
mkdir -p "$STATE/shim"
# The shims run without the AppImage's libraries, which a shell cannot load. A link or file the test
# copy opens is written down, never handed to this computer's own apps.
shim() { printf '#!/usr/bin/env -S -u LD_LIBRARY_PATH /bin/sh\n%s\n' "$2" > "$STATE/shim/$1"; chmod +x "$STATE/shim/$1"; }
shim pactl 'echo "the test session has no sound" >&2; exit 1'
shim pkexec 'exit 1'
shim xdg-open "echo \"\$@\" >> \"$STATE/opened.log\""
mine() { for p in $(pgrep -u "$USER"); do { tr '\0' '\n' < /proc/$p/environ; } 2>/dev/null | grep -qx "XDG_CONFIG_HOME=$P/config\|DBUS_SESSION_BUS_ADDRESS=$BUS\(,.*\)\?" && echo $p; done; }
case "$1" in
start)
  list=${ORITHER_TESTBED_WHATSAPP:-} helper=${ORITHER_TESTBED_WHATSAPP_HELPER:-} guard=()
  if [ -n "$list" ]; then
    no() { echo "no start on a real account: $1" >&2; exit 1; }
    [ -f "$list" ] && [ -O "$list" ] && [ "$(stat -c %a "$list")" = 600 ] || no "$list must be a file of yours that nobody else can read (chmod 600)"
    [ -x "$helper" ] || no "ORITHER_TESTBED_WHATSAPP_HELPER must name the helper, orither-whatsapp"
    list=$(realpath "$list") helper=$(realpath "$helper")
    timeout 10 env ORITHER_WHATSAPP_ONLY_TO="$list" "$helper" --guarded < /dev/null 2> /dev/null | grep -q '"event":"guard"' || no "this helper has no guard"
    guard=("ORITHER_WHATSAPP_ONLY_TO=$list" "ORITHER_DEV_WHATSAPP_HELPER=$STATE/whatsapp-helper")
  fi
  mkdir -p $P/config/dev.orither.desktop $P/data $P/cache $P/state $P/runtime $P/home; chmod 700 "$STATE" $P $P/runtime
  echo true > $P/config/dev.orither.desktop/autostart-set.json
  # The box ticked beforehand, so that the stand-in links by itself.
  client=$P/config/dev.orither.desktop/whatsapp-client.json
  [ -e $client ] || echo '{"mode":"native","understood":true}' > $client
  command -v bwrap > /dev/null || { echo "bubblewrap (bwrap) is needed to keep the test copy off this computer's devices" >&2; exit 1; }
  : > "$STATE/nothing"; mkdir -p "$STATE/tmp"
  # The names lead nowhere, and are looked up in this file before anybody is asked. Orither itself fetches
  # people's pictures, so on a real account it finds the server that has those (pps), and no other.
  { cat /etc/hosts; for name in {,www.,web.,api.,graph.}whatsapp.com {,static.,g.,v.,mmg.,pps.,media.,dit.,crashlogs.}whatsapp.net wa.me; do
    [ -n "$list" ] && [ $name = pps.whatsapp.net ] || printf '0.0.0.0 %s\n:: %s\n' $name $name; done; } > "$STATE/hosts"
  { grep -v '^hosts:' /etc/nsswitch.conf; echo 'hosts: files dns'; } > "$STATE/nsswitch.conf"
  if [ -n "$list" ]; then
    # Without a phone, the window shows only how to link one. This one is made up, and never answers.
    mkdir -p $P/data/dev.orither.desktop
    [ -e $P/data/dev.orither.desktop/peers.json ] || printf '[{"id":"%s","device":{"name":"No phone","kind":"phone"},"paired_at":1798000000}]' \
      8531dd4b1c014df84c72fe31d4e3f01814f2424fbe85250ac2eb5589cdc9a6db > $P/data/dev.orither.desktop/peers.json
    # What Orither starts as its helper: the guard is asked for again at each start, and only the helper is given
    # this computer's own names back. It keeps the AppImage's libraries, if there are any; the shell cannot.
    cat /etc/hosts > "$STATE/hosts.real"; cat /etc/nsswitch.conf > "$STATE/nsswitch.real"
    { echo '#!/usr/bin/env -S -u LD_LIBRARY_PATH LIBRARIES=${LD_LIBRARY_PATH} /bin/bash'
      printf 'export ORITHER_WHATSAPP_ONLY_TO=%q; helper=%q state=%q\n' "$list" "$helper" "$STATE"
      cat <<'WRAP'
"$helper" --guarded < /dev/null | grep -q '"event":"guard"' || { echo "this helper has no guard: not started" >&2; exit 3; }
exec bwrap --dev-bind / / --ro-bind "$state/hosts.real" /etc/hosts --ro-bind "$state/nsswitch.real" /etc/nsswitch.conf \
  ${LIBRARIES:+--setenv LD_LIBRARY_PATH "$LIBRARIES"} --die-with-parent -- "$helper" "$@"
WRAP
    } > "$STATE/whatsapp-helper"; chmod 700 "$STATE/whatsapp-helper"
  fi
  name=(); [ -z "${ORITHER_TESTBED_NAME:-}" ] || name=(--unshare-user --unshare-uts --hostname "$ORITHER_TESTBED_NAME")
  # A seccomp filter: socket(AF_BLUETOOTH) fails with EAFNOSUPPORT on x86_64, all else is allowed.
  python3 -I - "$STATE/nobt.bpf" <<'PY'
import struct, sys
LD, JEQ, RET = 0x20, 0x15, 0x06
steps = [(LD, 0, 0, 4), (JEQ, 0, 4, 0xC000003E), (LD, 0, 0, 0), (JEQ, 0, 2, 41), (LD, 0, 0, 16), (JEQ, 1, 0, 31),
         (RET, 0, 0, 0x7FFF0000), (RET, 0, 0, 0x00050000 | 97)]
open(sys.argv[1], "wb").write(b"".join(struct.pack("HBBI", *step) for step in steps))
PY
  Xvfb :$D -screen 0 1600x1000x24 -nolisten tcp -noreset > "$STATE/xvfb.log" 2>&1 & echo $! > "$STATE/xvfb.pid"
  # Xvfb's one monitor is 1280x1024 whatever the screen's size, and the pointer cannot leave it.
  for _ in $(seq 1 20); do
    DISPLAY=:$D xrandr --newmode full 0 1600 1600 1600 1600 1000 1000 1000 1000 2>/dev/null && break; sleep 0.25
  done
  DISPLAY=:$D xrandr --addmode screen full && DISPLAY=:$D xrandr --output screen --mode full
  # What the bus starts by itself (portals, the wallet) gets its surroundings from the bus: this
  # screen and this profile, never the real ones.
  env -u WAYLAND_DISPLAY DISPLAY=:$D GDK_BACKEND=x11 QT_QPA_PLATFORM=xcb HOME=$P/home XDG_CONFIG_HOME=$P/config XDG_CONFIG_DIRS=/etc/xdg \
    XDG_DATA_HOME=$P/data XDG_CACHE_HOME=$P/cache XDG_STATE_HOME=$P/state XDG_RUNTIME_DIR=$P/runtime \
    PULSE_SERVER=unix:/nonexistent DBUS_SYSTEM_BUS_ADDRESS=unix:path=/nonexistent \
    dbus-daemon --session --address=$BUS --nofork --nopidfile > "$STATE/dbus.log" 2>&1 & echo $! > "$STATE/dbus.pid"
  sleep 1
  DBUS_SESSION_BUS_ADDRESS=$BUS setsid python3 -I "$HERE/notifyd.py" serve > "$STATE/notes.log" 2>&1 < /dev/null &
  sleep 1
  setsid env -u WAYLAND_DISPLAY DISPLAY=:$D DBUS_SESSION_BUS_ADDRESS=$BUS GDK_BACKEND=x11 \
    HOME=$P/home ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk} ADB_VENDOR_KEYS=$HOME/.android/adbkey \
    XDG_CONFIG_HOME=$P/config XDG_CONFIG_DIRS=/etc/xdg XDG_DATA_HOME=$P/data XDG_CACHE_HOME=$P/cache XDG_STATE_HOME=$P/state \
    XDG_RUNTIME_DIR=$P/runtime WEBKIT_DISABLE_DMABUF_RENDERER=${WEBKIT_DISABLE_DMABUF_RENDERER-1} PULSE_SERVER=unix:/nonexistent DBUS_SYSTEM_BUS_ADDRESS=unix:path=/nonexistent \
    ANDROID_ADB_SERVER_PORT=$ADB_PORT ADB_USB=0 ORITHER_PHONE_APK=${ORITHER_PHONE_APK:-} PATH="$STATE/shim:/usr/local/bin:/usr/bin:/bin" \
    APPIMAGE_EXTRACT_AND_RUN=1 TMPDIR=$STATE/tmp RUST_LOG=${RUST_LOG:-info} "${guard[@]}" \
    bwrap --dev-bind / / "${name[@]}" --tmpfs /sys/class/video4linux --ro-bind "$STATE/nothing" /dev/uinput \
      --ro-bind "$STATE/hosts" /etc/hosts --ro-bind "$STATE/nsswitch.conf" /etc/nsswitch.conf --seccomp 9 -- "$2" "${@:3}" \
    > "$STATE/app.log" 2>&1 < /dev/null 9< "$STATE/nobt.bpf" &
  echo "log: $STATE/app.log"
  ;;
mcp)
  # The control socket of the Orither above is in this profile's runtime folder, never the real one.
  exec env -u WAYLAND_DISPLAY -u DISPLAY XDG_CONFIG_HOME=$P/config XDG_CONFIG_DIRS=/etc/xdg XDG_DATA_HOME=$P/data XDG_CACHE_HOME=$P/cache \
    XDG_STATE_HOME=$P/state XDG_RUNTIME_DIR=$P/runtime "$2" --mcp "${@:3}"
  ;;
click)
  python3 -I - "$2" "$3" ":$D" <<'PY'
import sys, time
from Xlib import X, display
from Xlib.ext import xtest
d = display.Display(sys.argv[3]); x, y = int(sys.argv[1]), int(sys.argv[2])
d.screen().root.warp_pointer(x, y); d.sync(); time.sleep(0.1)
xtest.fake_input(d, X.ButtonPress, 1); d.sync(); time.sleep(0.05); xtest.fake_input(d, X.ButtonRelease, 1); d.sync()
PY
  ;;
type) DISPLAY=:$D xdotool type --delay 40 -- "$2" ;;
key) DISPLAY=:$D xdotool key -- "${@:2}" ;;
notes) cat "$STATE/notes.log" ;;
note-click) DBUS_SESSION_BUS_ADDRESS=$BUS python3 -I "$HERE/notifyd.py" click "${@:2}" ;;
shot) import -display :$D -window root "$2" ;;
stop)
  for p in $(mine); do [ "$(cat /proc/$p/comm 2>/dev/null)" = orither ] && kill -TERM $p; done; sleep 5
  kill -TERM $(mine) 2>/dev/null; sleep 2; left=$(mine); [ -n "$left" ] && kill -KILL $left
  kill "$(cat "$STATE/dbus.pid")" "$(cat "$STATE/xvfb.pid")" 2>/dev/null; rm -f "${BUS#unix:path=}"
  ;;
*) sed -n '2,22p' "$0"; exit 1 ;;
esac
