#!/bin/bash
# The Android test phones: emulators from Google's SDK, picked by name, each on a port of its own and
# reached through an adb server of your own, so nothing here ever touches a real phone or port 5037.
#
#   android.sh [phone] <command>    phone: a17, a16, a13, a11, a10 (a16, or $ORITHER_TESTBED_PHONE);
#                                   a17-root and so on: the same Android without Play, where adb root works
#
#   start [emulator args]   create the phone if needed, boot it headless and silent, wait for it
#   run [emulator args]     the same in the foreground until it stops, for `slot emulator --`
#   wait                    until it has booted
#   adb <args>              adb, on your server, to this phone
#   texts                   the texts on the phone's screen, one per line
#   tap <text> [n]          taps the n-th element whose text or description is exactly <text>
#   shot <file.png>         a screenshot, through the console when adb cannot
#   scan <apk>              installs <apk> from the Files app as a person would, lets Play Protect
#                           scan it, and prints its verdict
#   keeps <old.apk> <new.apk>   updates Orither from one to the other with everything allowed, and names what
#                           Android took away with that. It removes the phone's Orither first
#   record <folder> [s]     for s seconds (600), each new screen as a screenshot and its words
#   stop
#
# Each phone has a netsimd of its own, which carries its Wi-Fi and Bluetooth, with its files in
# $ORITHER_TESTBED/android/run/<avd>/: emulators share one otherwise, and all fail when it does.
#
# Without adb, as with USB debugging off, the emulator's console still works:
#   console <words>         one console command, such as: sms send 5550100 Hi
#   tapxy <x> <y>           a tap at screen pixels
#   swipe <x1> <y1> <x2> <y2> [ms]
#   key back|home|recents|power|enter|delete|<web key name>
#   type <text>
#   log                     the file the phone's log goes to, on a11 and the -root phones
#
# ORITHER_TESTBED_ADB_PORT (or ANDROID_ADB_SERVER_PORT, default 5040): your adb server's port.
# ORITHER_TESTBED_EMULATOR_PORT: this phone's emulator port (a16 5580, a17 5582, a13 5584, a11 5586,
# a10 5588, -root 5590). A port other than the default gets an AVD of its own, so two sessions never share one.
set -e
SDK=${ANDROID_HOME:-$HOME/Android/Sdk}
NAME=${ORITHER_TESTBED_PHONE:-a16}
case "$1" in a1[01367]|a1[01367]-root) NAME=$1; shift ;; esac
# Play images, as people's phones have, but for Android 11's, whose Play image needs a licence of its
# own. Android 10 and 13 run no arm64 app: build one for them with -PoritherAbi=x86_64.
case "${NAME%-root}" in
a17) API=37.2; TAG=google_apis_playstore; PORT=5582; RAM=3072 ;;
a16) API=36; TAG=google_apis_playstore; PORT=5580; RAM=3072 ;;
a13) API=33; TAG=google_apis_playstore; PORT=5584; RAM=2560 ;;
a11) API=30; TAG=google_apis; PORT=5586; RAM=2048 ;;
a10) API=29; TAG=google_apis_playstore; PORT=5588; RAM=2048 ;;
*) echo "no such phone: $NAME" >&2; exit 1 ;;
esac
AVD=orither-$NAME
case "$NAME" in *-root) TAG=google_apis; PORT=5590 ;; esac
DEFAULT_PORT=$PORT
PORT=${ORITHER_TESTBED_EMULATOR_PORT:-$PORT}
[ "$PORT" = "$DEFAULT_PORT" ] || AVD=$AVD-$PORT
IMAGE="system-images;android-$API;$TAG;x86_64"
SERIAL=emulator-$PORT
ADB_PORT=${ORITHER_TESTBED_ADB_PORT:-${ANDROID_ADB_SERVER_PORT:-5040}}
[ "$ADB_PORT" != 5037 ] || { echo "port 5037 is the real adb server, which holds real phones: pick another" >&2; exit 1; }
# Our server takes no USB phone, looks for no phone on the network, and only knows the emulators it is told of.
export ANDROID_ADB_SERVER_PORT=$ADB_PORT ADB_USB=0 ADB_EMU=0 ADB_MDNS=0
STATE=${ORITHER_TESTBED:-$HOME/.cache/orither-testbed}/android
LOG=$STATE/$AVD.log LOGCAT=$STATE/$AVD.logcat
# The emulator's runtime and temporary folders, this phone's alone. netsimd is found through them, and writes
# its log there. The kernel stops that log at NETSIM_LOG_MB, which ends that netsimd: a broken one once wrote
# 14 GB into /tmp, which is memory. An emulator whose netsimd ends crashes, so that costs this phone only.
RUN=$STATE/run/$AVD
EMULATOR=(env XDG_RUNTIME_DIR="$RUN" TMPDIR="$RUN/tmp" ANDROID_TMP="$RUN/tmp" "$SDK/emulator/emulator")
NETSIM_LOG_MB=50

# This phone's netsimd: the one whose runtime folder is this phone's.
netsim_pids() {
  local p
  for p in $(pgrep -u "$(id -u)" -x netsimd || true); do
    if tr '\0' '\n' 2> /dev/null < "/proc/$p/environ" | grep -qxF "XDG_RUNTIME_DIR=$RUN"; then echo "$p"; fi
  done
}
netsim_end() { local p; for p in $(netsim_pids); do kill "$p" 2> /dev/null || true; done; }
# Runs beside the emulator <pid>: limits the log of its netsimd, and ends that netsimd once the emulator has
# gone, however it went.
tend() {
  local p
  while kill -0 "$1" 2> /dev/null; do
    for p in $(netsim_pids); do prlimit --pid "$p" --core=0 --fsize=$((NETSIM_LOG_MB << 20)) || true; done
    sleep 5
  done
  netsim_end
}
# The same on its own, holding nothing this script holds, such as the lock of `slot`.
tend_start() { # <emulator pid>
  (
    for fd in /proc/$BASHPID/fd/*; do n=${fd##*/}; [ "$n" -le 2 ] || eval "exec $n>&-" 2> /dev/null || true; done
    exec setsid bash "$0" "$NAME" tend "$1"
  ) > /dev/null 2>&1 < /dev/null &
}

listening() { (exec 3<>"/dev/tcp/127.0.0.1/$1") 2>/dev/null; }
# A server started here must not keep hold of what this script holds, such as the lock of `slot`.
serve() {
  listening "$ADB_PORT" && return
  (
    for fd in /proc/$BASHPID/fd/*; do n=${fd##*/}; [ "$n" -le 2 ] || eval "exec $n>&-" 2>/dev/null || true; done
    exec "$SDK/platform-tools/adb" -P "$ADB_PORT" start-server
  ) > /dev/null 2>&1
}
register() {
  serve
  listening $((PORT + 1)) && listening "$ADB_PORT" || return 0
  local say="host:emulator:$((PORT + 1))"
  (exec 3<>"/dev/tcp/127.0.0.1/$ADB_PORT" && printf '%04x%s' ${#say} "$say" >&3 && sleep 0.2) 2>/dev/null || true
}
adb() { ANDROID_SERIAL=$SERIAL "$SDK/platform-tools/adb" -P "$ADB_PORT" "$@"; }
online() { register; [ "$(adb get-state 2>/dev/null)" = device ]; }

# Sends the console commands on stdin, one a line ("sleep 0.1" waits), and prints what they answer.
console() {
  listening "$PORT" || { echo "no emulator on port $PORT" >&2; return 1; }
  local out
  out=$(
    exec 3<>"/dev/tcp/127.0.0.1/$PORT"
    printf 'auth %s\n' "$(cat "$HOME/.emulator_console_auth_token")" >&3
    while read -r line; do
      case "$line" in "sleep "*) sleep "${line#sleep }" ;; *) printf '%s\n' "$line" >&3 ;; esac
    done
    printf 'quit\n' >&3
    cat <&3 | tr -d '\r'
  )
  # The greeting and auth each end with OK.
  printf '%s\n' "$out" | awk 'seen >= 2 { if (!/^OK$/) print; if (/^KO/) bad = 1; next } /^OK$/ { seen++ } END { exit bad }'
}
# Whether the emulator on our port runs our AVD, so that nobody else's is stopped or reused.
ours() { [ "$(console <<< "avd name" | head -1)" = "$AVD" ]; }

# A key by its web name, over the emulator's gRPC: the console's `event send` reaches no key on new images.
key() {
  local name
  case "$1" in back) name=GoBack ;; home) name=GoHome ;; recents) name=AppSwitch ;; power) name=Power ;;
  enter) name=Enter ;; delete) name=Backspace ;; *) name=$1 ;; esac
  local found; found=$(console <<< "avd discoverypath" | head -1)
  # A gRPC frame holding a KeyboardEvent: eventType 2 (a press), key <name>.
  printf "\\0\\0\\0\\0\\$(printf %o $((${#name} + 4)))\\020\\002\\042\\$(printf %o ${#name})%s" "$name" |
    curl -sS --http2-prior-knowledge -H 'content-type: application/grpc' -H 'te: trailers' \
      -H "authorization: Bearer $(sed -n 's/^grpc.token=//p' "$found")" --data-binary @- -o /dev/null -D - \
      "http://127.0.0.1:$((PORT + 3000))/android.emulation.control.EmulatorController/sendKey" |
    grep -q '^grpc-status: 0'
}
swipe() {
  local x1=$1 y1=$2 x2=$3 y2=$4 ms=${5:-300} steps=12 i
  {
    echo "event mouse $x1 $y1 0 1"
    for i in $(seq 1 $steps); do
      echo "sleep $(awk "BEGIN { print $ms / $steps / 1000 }")"
      echo "event mouse $((x1 + (x2 - x1) * i / steps)) $((y1 + (y2 - y1) * i / steps)) 0 1"
    done
    echo "sleep 0.05"
    echo "event mouse $x2 $y2 0 0"
  } | console
}

create() {
  [ -x "$SDK/emulator/emulator" ] || "$SDK/cmdline-tools/latest/bin/sdkmanager" --install emulator < /dev/null
  [ -f "$SDK/${IMAGE//;//}/system.img" ] || "$SDK/cmdline-tools/latest/bin/sdkmanager" --install "$IMAGE" < /dev/null
  [ -f "$SDK/${IMAGE//;//}/system.img" ] || { echo "could not install $IMAGE" >&2; exit 1; }
  "$SDK/cmdline-tools/latest/bin/avdmanager" list avd -c | grep -qx "$AVD" && return
  echo no | "$SDK/cmdline-tools/latest/bin/avdmanager" create avd -n "$AVD" -k "$IMAGE" -d pixel_7 --force
  local config=$HOME/.android/avd/$AVD.avd/config.ini
  case "$TAG" in *playstore) sed -i 's/^PlayStore.enabled=no/PlayStore.enabled=yes/' "$config" ;; esac
}
# Leaves the emulator's command in ARGS, or stops where the port is taken.
prepare() {
  mkdir -p "$STATE"
  if listening "$PORT"; then
    ours || { echo "port $PORT holds another emulator; set ORITHER_TESTBED_EMULATOR_PORT" >&2; exit 1; }
    register; echo "$SERIAL is already up" >&2; exit 0
  fi
  create
  netsim_end # one left over from a run that was cut short
  mkdir -p "$RUN/tmp"; chmod 700 "$RUN"; rm -f "$RUN"/tmp/netsim.ini*
  # With no keyboard of its own, nothing can type on it, or press Home, without adb.
  sed -i "s/^hw.keyboard=.*/hw.keyboard=yes/; s/^hw.ramSize=.*/hw.ramSize=$RAM/" "$HOME/.android/avd/$AVD.avd/config.ini"
  serve
  ARGS=(-avd "$AVD" -port "$PORT" -no-window -no-audio -no-boot-anim -no-metrics -gpu swiftshader_indirect
    -no-snapshot-save -grpc $((PORT + 3000)) -grpc-use-token -logcat '*:I' -logcat-output "$LOGCAT" "$@")
}
booted() {
  local i
  for i in $(seq 1 200); do
    if online && [ "$(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = 1 ]; then
      # A phone still shows its on-screen keyboard, despite that keyboard.
      adb shell settings put secure show_ime_with_hard_keyboard 1
      return
    fi
    sleep 3
  done
  echo "$SERIAL did not boot in ten minutes; see $LOG" >&2
  return 1
}

texts() { register; adb exec-out uiautomator dump /dev/tty 2>/dev/null | grep -o -E '(text|content-desc)="[^"]+"' | sed -E 's/^(text|content-desc)="//; s/"$//'; }
tap() {
  register
  local xml; xml=$(adb exec-out uiautomator dump /dev/tty 2>/dev/null)
  local point; point=$(python3 -I - "$xml" "$1" "${2:-0}" <<'PY'
import re, sys
xml, want, nth = sys.argv[1], sys.argv[2], int(sys.argv[3])
hits = []
for node in re.findall(r"<node [^>]*>", xml):
    t = re.search(r' text="([^"]*)"', node); d = re.search(r'content-desc="([^"]*)"', node)
    if (t and t.group(1) == want) or (d and d.group(1) == want):
        x1, y1, x2, y2 = map(int, re.search(r'bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', node).groups())
        hits.append(f"{(x1 + x2) // 2} {(y1 + y2) // 2}")
print(hits[nth] if len(hits) > nth else "")
PY
)
  [ -n "$point" ] || { echo "no element: $1" >&2; return 1; }
  adb shell input tap $point
}
shot() {
  if online && adb exec-out screencap -p > "$1" 2>/dev/null && [ -s "$1" ]; then return; fi
  local dir; dir=$(mktemp -d)
  console <<< "screenrecord screenshot $dir" > /dev/null
  local i; for i in $(seq 1 40); do ls "$dir"/*.png > /dev/null 2>&1 && break; sleep 0.25; done
  sleep 0.3
  mv "$dir"/*.png "$1"
  rmdir "$dir"
}

# Every screen that differs from the one before, until the time is up.
record() {
  mkdir -p "$1"
  local until=$((SECONDS + ${2:-600})) last= said n=0
  while [ $SECONDS -lt $until ]; do
    said=$(texts | tr '\n' '|')
    if [ -n "$said" ] && [ "$said" != "$last" ]; then
      last=$said; n=$((n + 1))
      shot "$1/$(printf %02d $n).png"
      echo "$(printf %02d $n): $said"
    fi
    sleep 1
  done
}

# What Orither may do on the phone, one a line, as Android says it.
allowed() {
  adb shell dumpsys package dev.orither | tr -d '\r' | sed -n 's/^ *\([A-Za-z_.0-9]*\): granted=true.*/\1/p'
  adb shell appops get dev.orither | tr -d '\r' | sed -n 's/^\([A-Z_]*\): allow.*/app-op \1/p' | grep -E 'MANAGE_EXTERNAL_STORAGE|REQUEST_INSTALL' || true
  adb shell settings get secure enabled_notification_listeners | tr -d '\r' | tr ':' '\n' | sed -n 's/^dev.orither.*/notification access/p'
}
# Updates Orither from <old.apk> to <new.apk>, and fails if Android took anything away with that.
keeps() {
  register
  adb uninstall dev.orither > /dev/null 2>&1 || true
  adb install -g "$1" > /dev/null
  local listener before after gone
  listener=$(adb shell cmd package query-services --brief -a android.service.notification.NotificationListenerService | tr -d '\r ' | grep '^dev.orither/' | head -1)
  adb shell "appops set dev.orither MANAGE_EXTERNAL_STORAGE allow; pm grant dev.orither android.permission.WRITE_SECURE_SETTINGS; ${listener:+cmd notification allow_listener $listener}" > /dev/null 2>&1 || true
  before=$(allowed | sort -u)
  adb install -r "$2" > /dev/null
  after=$(allowed | sort -u)
  gone=$(comm -23 <(echo "$before") <(echo "$after"))
  echo "allowed before: $(wc -l <<< "$before"), after: $(wc -l <<< "$after")"
  [ -z "$gone" ] && { echo "nothing was taken away"; return; }
  echo "TAKEN AWAY by the update:"; echo "$gone"; return 1
}

case "$1" in
start)
  shift; prepare "$@"
  nohup "${EMULATOR[@]}" "${ARGS[@]}" > "$LOG" 2>&1 < /dev/null &
  tend_start $!
  booted
  echo "$SERIAL is up ($AVD)"
  ;;
run) shift; prepare "$@"; tend_start $$; exec "${EMULATOR[@]}" "${ARGS[@]}" > "$LOG" 2>&1 < /dev/null ;;
tend) tend "$2" ;;
wait) booted; echo "$SERIAL is up ($AVD)" ;;
adb)
  shift
  # Ending the server needs no phone, and must not start it first.
  [ "$1" = kill-server ] || register
  adb "$@"
  ;;
texts) texts ;;
tap) tap "$2" "$3" ;;
shot) shot "$2" ;;
console) shift; console <<< "$*" ;;
tapxy) printf 'event mouse %s %s 0 1\nsleep 0.08\nevent mouse %s %s 0 0\n' "$2" "$3" "$2" "$3" | console ;;
swipe) shift; swipe "$@" ;;
key) key "$2" ;;
type) shift; console <<< "event text $*" ;;
log) echo "$LOGCAT" ;;
scan)
  name=scan-$RANDOM.apk
  register
  adb uninstall dev.orither > /dev/null 2>&1 || true
  adb push "$2" /sdcard/Download/$name > /dev/null
  adb shell am start -a android.intent.action.VIEW -d content://com.android.externalstorage.documents/document/primary%3ADownload -t vnd.android.document/directory > /dev/null 2>&1
  sleep 3; tap $name; sleep 4; tap Install || true; sleep 10
  verdict=$(texts | tr '\n' '|')
  case "$verdict" in *"Scan app"*) tap "Scan app"; sleep 20; verdict=$(texts | tr '\n' '|');; esac
  echo "Play Protect: $verdict"
  adb shell rm -f /sdcard/Download/$name
  ;;
record) record "$2" "$3" ;;
keeps) keeps "$2" "$3" ;;
stop)
  if listening "$PORT"; then
    ours || { echo "the emulator on port $PORT is not $AVD" >&2; exit 1; }
    console <<< kill > /dev/null || true
    for _ in $(seq 1 40); do listening "$PORT" || break; sleep 0.5; done
  fi
  netsim_end
  ;;
*) sed -n '2,35p' "$0"; exit 1 ;;
esac
