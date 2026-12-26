#!/usr/bin/env bash
# The checks of the link that need a real Android (link-lab.sh covers the networks). The phone is one of
# android.sh, running, with Orither already linked to the computer build each check is given.
#
#   phone-link.sh restarts <orither build> [times]   force stop and open, 30 times: connected every time,
#                                                    with no child of the app left behind
#   phone-link.sh network <orither build> [times]    Wi-Fi off, 40 s, mobile data off, 60 s, both on,
#                                                    6 times: both screens must say connected again
#   phone-link.sh closed <orither build> [minutes]   the computer's Orither closed for 10 min, then opened
#   phone-link.sh idle <orither build> [minutes]     the phone in battery saving, 5 min each in light and deep
#                                                    idle: does a request get through, and a notification back?
#   phone-link.sh file <orither build> [MB] [toggle] a file of 50 MB shared from the phone arrives whole; with
#                                                    `toggle`, mobile data goes off and on all the while
#   phone-link.sh reboot [times]                     the phone restarted with its cable out (see below)
#
# ORITHER_TESTBED, ORITHER_TESTBED_PHONE and ORITHER_TESTBED_EMULATOR_PORT as for android.sh. The computer
# gets an adb server of its own, on the phone's port + 1, which sees no phone. A time passes when both
# screens say connected within 60 s; PATIENCE watches a failed one longer (60). Exit status 0 only if every
# time passed. Logs are kept in $ORITHER_TESTBED/phone-link/. `network` reads the computer's window with
# tesseract and ImageMagick.
set -u
export LC_ALL=C.UTF-8 # a comma for a decimal point, as some languages write it, breaks the sums with EPOCHREALTIME
here=$(cd "$(dirname "$0")" && pwd)
PHONE=${ORITHER_TESTBED_PHONE:-a16}
export ORITHER_TESTBED=${ORITHER_TESTBED:-$HOME/.cache/orither-testbed}
PHONE_ADB=${ORITHER_TESTBED_ADB_PORT:-${ANDROID_ADB_SERVER_PORT:-5040}}
PATIENCE=${PATIENCE:-60}
OUT=$ORITHER_TESTBED/phone-link/$(date +%m%d-%H%M%S)

phone() { ORITHER_TESTBED_ADB_PORT=$PHONE_ADB "$here/android.sh" "$PHONE" adb "$@"; }
on_phone() { phone shell "$@" | tr -d '\r'; }
desktop() { ORITHER_TESTBED_ADB_PORT=$((PHONE_ADB + 1)) RUST_LOG=${RUST_LOG:-info,orither_link=debug} "$here/desktop.sh" "$@"; }

[ "$(on_phone getprop sys.boot_completed)" = 1 ] || { echo "no running phone: start it with android.sh $PHONE" >&2; exit 2; }
app_uid=$(on_phone "dumpsys package dev.orither 2>/dev/null | grep -m1 -oE '(userId|appId)=[0-9]+'" | cut -d= -f2)
[ -n "$app_uid" ] || { echo "Orither is not installed on the phone" >&2; exit 2; }
mkdir -p "$OUT"

# The app's main process, and the processes it started that are still there.
main_pid() { on_phone ps -A -o PID,PPID,NAME | awk '$3=="dev.orither" {parent[$1]=$2} END {for (p in parent) if (!(parent[p] in parent)) print p}' | head -1; }
children() { local main; main=$(main_pid); on_phone ps -A -o PID,PPID,ETIME,NAME | awk -v m="$main" '$2==m {printf "%s(%s, running %s) ", $1, $4, $3}'; }
# The link's sockets for finding devices on the network are made last, so their port 5353 says it started.
link_up() { [ "$(on_phone 'cat /proc/net/udp /proc/net/udp6' | awk -v u="$app_uid" '$8==u' | grep -c ':14E9 ')" -gt 0 ]; }
reopen() { phone shell am force-stop dev.orither; sleep 2; phone shell am start -n dev.orither/.MainActivity >/dev/null 2>&1; }

# The title of the link's own notification, whatever others the app has posted.
phone_says() { on_phone "dumpsys notification --noredact 2>/dev/null | grep -A30 'NotificationRecord.*pkg=dev.orither ' | grep -m1 -E 'android.title=.*\((Connected to |Waiting for your computer)'" | sed -E 's/.*String \((.*)\).*/\1/'; }
# What the computer's window says of the phone: the way it is connected, or that it is not. Under the phone's
# name, which stands in the header up to 0.6.5 and at the top of the sidebar since: the whole corner is read.
computer_says() {
  desktop shot "$OUT/window.png" >/dev/null 2>&1
  magick "$OUT/window.png" -crop 460x130+0+0 +repage -colorspace Gray -resize 300% png:- 2>/dev/null |
    tesseract - - --psm 11 2>/dev/null |
    grep -m1 -oE 'Not connected|Connecting|USB cable|Same Wi-?Fi|Bluetooth|Over the internet' || echo 'nothing readable'
}
# Waits until both screens say connected, twice in a row, and prints after how many seconds since <since> they
# first did.
back_within() { # <since> <seconds> <samples file>
  local first='' p c
  while [ $((SECONDS - $1)) -lt "$2" ]; do
    p=$(phone_says) c=
    [[ $p == Connected* ]] && c=$(computer_says) # reading the window takes longer: only once it can matter
    echo "$(date +%T) +$((SECONDS - $1))s phone: ${p:-nothing} | computer: ${c:-not looked at}" >> "$3"
    if [[ $c =~ ^(USB|Same|Bluetooth|Over) ]]; then # only a way it names counts, never words it cannot read
      [ -n "$first" ] && { echo "$first"; return 0; }
      first=$((SECONDS - $1))
    else first=; fi
    sleep 1
  done
  return 1
}

# Both logs of this time and what runs on the phone, as they are now.
keep() { # <folder> <where the computer's log stood>
  phone logcat -d -v threadtime > "$1/phone.log"
  on_phone ps -A -o PID,PPID,ETIME,NAME > "$1/ps.txt"
  tail -c +"$2" "$ORITHER_TESTBED/desktop/app.log" > "$1/computer.log"
}

network() {
  local app=$1 times=${2:-6} failed=0 i dir from since after
  [ -x "$app" ] || { echo "no such build: $app" >&2; exit 2; }
  trap 'phone shell "svc wifi enable; svc data enable"; desktop stop >/dev/null 2>&1' EXIT
  desktop start "$app" >/dev/null
  phone logcat -G 16M # so that a whole time fits, to be read at its end
  for i in $(seq 1 "$times"); do
    dir=$OUT/network-$i; mkdir -p "$dir"
    if ! back_within $SECONDS 90 "$dir/before.txt" >/dev/null; then
      echo "network $i: not connected before it began; opening the phone app again"; reopen
      back_within $SECONDS 90 "$dir/before.txt" >/dev/null || { echo "network: the two do not connect at all"; return 1; }
    fi
    phone logcat -c
    from=$(($(stat -c %s "$ORITHER_TESTBED/desktop/app.log") + 1))
    # Where in the link's keepalive the network goes changes how soon the loss shows: not the same moment each time.
    sleep $((RANDOM % 7))
    phone shell svc wifi disable; sleep 40
    phone shell svc data disable; sleep 60
    phone shell 'svc wifi enable; svc data enable'; since=$SECONDS
    if after=$(back_within $since 60 "$dir/samples.txt"); then
      echo "network $i: back after $after s"; keep "$dir" "$from"
    else
      keep "$dir" "$from" # before anything is restarted
      if [ "$PATIENCE" -gt 60 ] && after=$(back_within $since "$PATIENCE" "$dir/samples.txt"); then
        echo "network $i: back after $after s"; keep "$dir" "$from"
      else
        echo "network $i: not back after $PATIENCE s; the app's children: $(children)"; keep "$dir" "$from"; after=
      fi
    fi
    [ -n "$after" ] && [ "$after" -le 60 ] || failed=$((failed + 1))
    echo "network $i: endpoint made anew: phone $(grep -c 'making it anew' "$dir/phone.log"), computer $(grep -c 'making it anew' "$dir/computer.log")"
    if [ -z "$after" ]; then
      reopen; since=$SECONDS
      echo "network $i: after opening the phone app again: $(after=$(back_within $since 90 "$dir/after-reopen.txt") && echo "back after $after s" || echo 'still not connected')"
    fi
  done
  echo "network: $((times - failed)) of $times passed; logs in $OUT"
  [ "$failed" = 0 ]
}

# Force stops and opens the app, and times each start until the phone says connected. A start passes when
# that takes at most SESSION seconds (30) and no child of the app is left 6 s after.
restarts() {
  local app=$1 times=${2:-30} failed=0 i since after left limit=${SESSION:-30}
  [ -x "$app" ] || { echo "no such build: $app" >&2; exit 2; }
  trap 'desktop stop >/dev/null 2>&1' EXIT
  desktop start "$app" >/dev/null
  back_within $SECONDS 90 "$OUT/before.txt" >/dev/null || { echo "restarts: the two do not connect at all"; return 1; }
  for i in $(seq 1 "$times"); do
    phone logcat -c; since=$EPOCHREALTIME; reopen
    after=
    while (( ${EPOCHREALTIME%.*} - ${since%.*} < limit )); do
      [[ $(phone_says) == Connected* ]] && { after=$(awk -v a="$since" -v b="$EPOCHREALTIME" 'BEGIN { printf "%.1f", b - a - 2 }'); break; }
    done # reopen itself waits 2 s between the stop and the start
    while (( ${EPOCHREALTIME%.*} - ${since%.*} < 9 )); do sleep 1; done
    left=$(children) # a child still here by now never got as far as running its program
    if [ -n "$after" ] && [ -z "$left" ]; then echo "start $i: connected after $after s"
    else
      failed=$((failed + 1))
      echo "start $i: FAILED, $([ -n "$after" ] && echo "connected after $after s" || echo "not connected within $limit s")${left:+, left behind: $left}"
      phone logcat -d -v threadtime > "$OUT/start-$i.log"
    fi
  done
  echo "restarts: $((times - failed)) of $times passed"
  [ "$failed" = 0 ]
}

# How long the phone took to be back, from the computer's log, which tells hundredths of a second where the
# screens tell seconds. In a test session the computer's first act for a phone that connects, asking about its
# sound, is logged, since it has none; that line stands for "connected".
return_times() { # <computer log>
  sed 's/\x1b\[[0-9;]*m//g' "$1" | awk '
    $1 ~ /^20[0-9][0-9]-[0-9][0-9]-[0-9][0-9]T/ {
      split($1, part, /[T:Z]/); now = part[2] * 3600 + part[3] * 60 + part[4]
      if (start == "") start = now
      if (dial == "" && /reaching [0-9a-f]+: (dialing|ringing)/) dial = now
      if (up == "" && /features::hardware/) up = now
    }
    END {
      if (up == "") { print "the log does not show the phone back"; exit }
      printf "%.2f s after its first line", up - start
      if (dial != "") printf ", %.2f s after its first call", up - dial
      print ""
    }'
}

# Closes the computer's Orither for a while with the phone left alone, then opens it: how often the phone made
# its network endpoint anew meanwhile, and how long after opening until both say connected.
closed() {
  local app=$1 minutes=${2:-10} since after
  [ -x "$app" ] || { echo "no such build: $app" >&2; exit 2; }
  trap 'desktop stop >/dev/null 2>&1' EXIT
  desktop start "$app" >/dev/null
  back_within $SECONDS 90 "$OUT/before.txt" >/dev/null || { echo "closed: the two do not connect at all"; return 1; }
  phone logcat -G 16M; phone logcat -c
  desktop stop >/dev/null 2>&1; echo "closed: the computer's Orither closed at $(date +%T) for $minutes min"
  sleep $((minutes * 60))
  phone logcat -d -v threadtime > "$OUT/phone.log"
  echo "closed: endpoint made anew by the phone $(grep -c 'making it anew' "$OUT/phone.log") times"
  grep 'making it anew' "$OUT/phone.log" | awk '{print "closed:   at " $2}'
  since=$SECONDS; desktop start "$app" >/dev/null
  after=$(back_within $since 180 "$OUT/samples.txt") || after=
  cp "$ORITHER_TESTBED/desktop/app.log" "$OUT/computer.log"
  echo "closed: the computer saw the phone back $(return_times "$OUT/computer.log")"
  [ -n "$after" ] && echo "closed: both screens said connected $after s after opening" || { echo "closed: not connected 180 s after opening"; return 1; }
}

# Asks the phone through the computer for something only the phone knows, and says how long the answer took.
ask() { "$here/mcp.py" --call files_roots '{}' -- env ORITHER_TESTBED_ADB_PORT=$((PHONE_ADB + 1)) "$here/desktop.sh" mcp "$1" 2>&1 | grep '^files_roots' || echo "files_roots: nothing came back"; }
# The other way: posts a notification on the phone and says how long until the computer showed it.
tell() { # <title>
  local since=$EPOCHREALTIME
  phone shell "cmd notification post -t '$1' '$1' 'from the phone'" >/dev/null 2>&1
  while (( ${EPOCHREALTIME%.*} - ${since%.*} < 90 )); do
    desktop notes 2>/dev/null | grep -qF "$1" && { awk -v a="$since" -v b="$EPOCHREALTIME" 'BEGIN { printf "shown after %.1f s\n", b - a }'; return; }
    sleep 0.2
  done
  echo "not shown within 90 s"
}

# The phone lies still with its screen off, unplugged and battery saver on, first in light idle and then in deep
# idle, which Android enters on command. After <minutes> in each, the computer asks it for something and the phone
# tells the computer something. An emulator never suspends, so this says nothing about the battery.
idle() {
  local app=$1 minutes=${2:-5} pid state stamp failed=0 asked told prefs=$ORITHER_TESTBED/desktop/profile/config/dev.orither.desktop
  wake="dumpsys deviceidle unforce; dumpsys battery reset; settings put global low_power 0; input keyevent WAKEUP" # the trap's too
  [ -x "$app" ] || { echo "no such build: $app" >&2; exit 2; }
  mkdir -p "$prefs"; echo true > "$prefs/ai-control.json" # the computer's tool server, which `ask` speaks to
  trap 'phone shell "$wake" >/dev/null; desktop stop >/dev/null 2>&1' EXIT
  desktop start "$app" >/dev/null
  back_within $SECONDS 90 "$OUT/before.txt" >/dev/null || { echo "idle: the two do not connect at all"; return 1; }
  phone shell appops set dev.orither MANAGE_EXTERNAL_STORAGE allow
  stamp=$(date +%H%M%S)
  echo "idle: awake, $(ask "$app"); notification $(tell "awake $stamp")"
  echo "idle: the app is exempt from battery saving: $(on_phone cmd deviceidle whitelist | grep -c ',dev.orither,')"
  for state in light deep; do
    phone shell "input keyevent HOME; input keyevent SLEEP; dumpsys battery unplug; settings put global low_power 1; dumpsys deviceidle force-idle $state" >/dev/null
    pid=$(main_pid)
    echo "idle: still from $(date +%T) for $minutes min, $state idle: $(on_phone dumpsys deviceidle get "$state")"
    sleep $((minutes * 60))
    echo "idle: at $(date +%T) $state idle: $(on_phone dumpsys deviceidle get "$state"), same app process: $([ "$(main_pid)" = "$pid" ] && echo yes || echo no)"
    echo "idle: the computer says: $(computer_says); the phone says: $(phone_says)"
    asked=$(ask "$app"); told=$(tell "$state $stamp")
    echo "idle: $state, $asked"
    echo "idle: $state, again, $(ask "$app")"
    echo "idle: $state, notification $told"
    echo "idle: $state, at the end still $(on_phone dumpsys deviceidle get "$state")"
    [[ $told == shown* && $asked != *error* && $asked != *nothing* ]] || failed=$((failed + 1))
    phone shell "$wake" >/dev/null
    back_within $SECONDS 90 "$OUT/after-$state.txt" >/dev/null || echo "idle: $state, not connected 90 s after waking"
  done
  [ "$failed" = 0 ]
}

# Sends a file from the phone to the computer and says whether it arrived whole and after how long. With
# `toggle`, mobile data goes off and on all the while, Wi-Fi staying on.
send_file() { # <build> [MB] [toggle]
  local app=$1 mb=${2:-50} how=${3:-} name id='' computer want where='' since took='' flip='' ticks=0
  local home=$ORITHER_TESTBED/desktop/profile/home
  [ -x "$app" ] || { echo "no such build: $app" >&2; exit 2; }
  trap 'phone shell "svc data enable; rm -f /sdcard/Download/lab-*.bin" >/dev/null; desktop stop >/dev/null 2>&1' EXIT
  desktop start "$app" >/dev/null
  back_within $SECONDS 90 "$OUT/before.txt" >/dev/null || { echo "file: the two do not connect at all"; return 1; }
  computer=$(phone_says); computer=${computer#Connected to }
  name=lab-$(date +%H%M%S).bin
  phone shell appops set dev.orither MANAGE_EXTERNAL_STORAGE allow
  phone shell "dd if=/dev/urandom of=/sdcard/Download/$name bs=1048576 count=$mb" >/dev/null 2>&1
  want=$(on_phone sha256sum "/sdcard/Download/$name" | cut -d' ' -f1)
  # Orither takes only content:// addresses from a share, as from any app: the media library's for the file.
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    id=$(on_phone "content query --uri content://media/external/file --projection _id --where \"_display_name='$name'\"" |
      sed -n 's/.*_id=\([0-9]*\).*/\1/p' | head -1)
    [ -n "$id" ] && break
    sleep 1
  done
  [ -n "$id" ] || { echo "file: the phone's media library does not list $name"; return 1; }
  phone logcat -G 16M; phone logcat -c
  if [ "$how" = toggle ]; then
    ( while :; do phone shell "svc data disable; sleep 1; svc data enable; sleep 1" >/dev/null 2>&1; echo >> "$OUT/toggles"; done ) &
    flip=$!
    # A switch takes seconds to reach the network, longer than a short file takes to go: the first is waited for.
    for _ in $(seq 30); do [ -s "$OUT/toggles" ] && break; sleep 1; done
  fi
  phone shell "input keyevent WAKEUP; am start -a android.intent.action.SEND -t application/octet-stream \
    --eu android.intent.extra.STREAM content://media/external/file/$id -n dev.orither/.feature.share.ShareActivity" >/dev/null 2>&1
  sleep 3
  ORITHER_TESTBED_ADB_PORT=$PHONE_ADB "$here/android.sh" "$PHONE" tap "$computer" >/dev/null ||
    { echo "file: no computer to pick on the share screen"; return 1; }
  since=$EPOCHREALTIME
  while (( ${EPOCHREALTIME%.*} - ${since%.*} < 300 )); do
    where=$(find "$home" -type f -name "$name" -size "$((mb * 1048576))c" 2>/dev/null | head -1)
    [ -n "$where" ] && { took=$(awk -v a="$since" -v b="$EPOCHREALTIME" 'BEGIN { printf "%.1f", b - a }'); break; }
    sleep 0.5
    (( ++ticks % 20 )) || [ "$(phone get-state 2>/dev/null)" = device ] || { echo "file: the phone is gone"; break; }
  done
  [ -n "$flip" ] && { kill "$flip" 2>/dev/null; wait "$flip" 2>/dev/null; }
  phone shell svc data enable
  phone logcat -d -v threadtime > "$OUT/phone.log"; cp "$ORITHER_TESTBED/desktop/app.log" "$OUT/computer.log"
  [ "$how" = toggle ] && echo "file: mobile data went off and on $(cat "$OUT/toggles" 2>/dev/null | wc -l) times"
  echo "file: endpoint made anew: phone $(grep -c 'making it anew' "$OUT/phone.log"), computer $(grep -c 'making it anew' "$OUT/computer.log")"
  [ -n "$took" ] || { echo "file: $mb MB not there 300 s after the send; there is: $(find "$home" -name "$name*" -printf '%f %s bytes; ')"; return 1; }
  [ "$(sha256sum "$where" | cut -d' ' -f1)" = "$want" ] || { echo "file: $mb MB arrived after $took s but not as sent"; return 1; }
  echo "file: $mb MB arrived whole after $took s"
  rm -f "$where"
}

# The phone restarts with its cable out, a few times: does the helper come back, and how long after the PIN?
# Before: a setup done over tools/testbed/cable.py (run with --adb on the computer's port, the phone's + 1),
# the computer's Orither running, CABLE the cable's --dir, PIN the phone's.
reboot() {
  local times=${1:-5} i since after failed=0
  [ -n "${CABLE:-}" ] && [ -n "${PIN:-}" ] || { echo "reboot: set CABLE (cable.py's --dir) and PIN" >&2; exit 2; }
  cable() { "$here/cable.py" "$@" --dir "$CABLE"; }
  for i in $(seq 1 "$times"); do
    cable out >/dev/null || { echo "restart $i: the cable would not come out"; return 1; }
    phone reboot; sleep 10
    until [ "$(on_phone getprop sys.boot_completed 2>/dev/null)" = 1 ]; do sleep 2; done; sleep 8
    cable check out >/dev/null || { echo "restart $i: the computer's adb still reaches the phone"; return 1; }
    phone shell "input keyevent WAKEUP; sleep 1; input swipe 540 2000 540 500; sleep 2; input text $PIN; input keyevent ENTER"
    since=$SECONDS after=
    while [ $((SECONDS - since)) -lt 120 ]; do
      on_phone ps -A -o ARGS | grep -q 'dev\.orither\.engine\.Main' && { after=$((SECONDS - since)); break; }
      sleep 1
    done
    cable check out >/dev/null || { echo "restart $i: the computer's adb reached the phone meanwhile: does not count"; return 1; }
    if [ -n "$after" ]; then echo "restart $i: helper back $after s after the PIN; computer says $(computer_says)"
    else failed=$((failed + 1)); echo "restart $i: no helper 120 s after the PIN; computer says $(computer_says)"; phone logcat -d -v threadtime > "$OUT/restart-$i.log"; fi
  done
  echo "restarts of the phone: helper back $((times - failed)) of $times times"
  [ "$failed" = 0 ]
}

case "${1:-}" in
restarts) [ -n "${2:-}" ] || { sed -n '2,20p' "$0"; exit 2; }; restarts "$2" "${3:-30}" ;;
network) [ -n "${2:-}" ] || { sed -n '2,20p' "$0"; exit 2; }; network "$2" "${3:-6}" ;;
closed) [ -n "${2:-}" ] || { sed -n '2,20p' "$0"; exit 2; }; closed "$2" "${3:-10}" ;;
idle) [ -n "${2:-}" ] || { sed -n '2,20p' "$0"; exit 2; }; idle "$2" "${3:-5}" ;;
file) [ -n "${2:-}" ] || { sed -n '2,20p' "$0"; exit 2; }; send_file "$2" "${3:-50}" "${4:-}" ;;
reboot) reboot "${2:-5}" ;;
*) sed -n '2,20p' "$0"; exit 2 ;;
esac
