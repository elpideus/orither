#!/bin/bash
# Makes a test phone refuse what ordinary people's phones refuse, as far as an emulator can.
#
#   restrict.sh [phone] plain             Developer options and USB debugging off
#   restrict.sh [phone] xiaomi            what HyperOS refuses; prints the ANDROID_HOME to start the desktop with
#   restrict.sh [phone] reset             undoes whichever is on
#
# The phone is picked as for android.sh, with the same environment, and must be running.
# What is real and what is imitation:
#   plain       Real settings. Control goes on without adb: android.sh console, tapxy, key, type, shot.
#   xiaomi      Nothing here is HyperOS. Real Android behaviour: the app may not run in the background, so no
#               BOOT_COMPLETED, and may not draw over other apps. Imitation: the app is force-stopped when
#               swiped from recents (a loop on this computer), and adb calls the phone a Redmi and refuses
#               installs, `install -g`, input, grants and secure settings in a Xiaomi's words (a wrapper).
#               Only adb commands run through the wrapper are refused, never the touches Orither's engine
#               injects on the phone.
#               XIAOMI_INSTALL_VIA_USB=1 lets plain installs through, as with that switch on.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
SDK=${ANDROID_HOME:-$HOME/Android/Sdk}
NAME=${ORITHER_TESTBED_PHONE:-a16}
case "$1" in a1[01367]|a1[01367]-root) NAME=$1; shift ;; esac
STATE=${ORITHER_TESTBED:-$HOME/.cache/orither-testbed}/restrict-$NAME
mkdir -p "$STATE"
phone() { "$HERE/android.sh" "$NAME" "$@"; }
shell() { phone adb shell "$@"; }

stop_watching() { [ ! -f "$STATE/watch.pid" ] || kill "$(cat "$STATE/watch.pid")" 2>/dev/null || true; rm -f "$STATE/watch.pid"; }

# On the app's package, so there is nothing to set before it is on the phone.
hold_back() { shell cmd appops set dev.orither RUN_ANY_IN_BACKGROUND ignore && shell cmd appops set dev.orither SYSTEM_ALERT_WINDOW ignore; }

# HyperOS ends an app swiped from recents; Android alone keeps its process.
watch() {
  local seen=
  until hold_back; do phone adb get-state > /dev/null 2>&1 || return; sleep 1; done
  while phone adb get-state > /dev/null 2>&1; do
    if shell dumpsys activity recents 2>/dev/null | grep -q 'dev\.orither/'; then
      seen=1
    elif [ -n "$seen" ]; then
      shell am force-stop dev.orither
      seen=
    fi
    sleep 1
  done
}

wrapper() {
  mkdir -p "$STATE/xiaomi-sdk/platform-tools"
  { printf '#!/bin/bash\nREAL=%q\n' "$SDK/platform-tools/adb"; cat <<'SH'; } > "$STATE/xiaomi-sdk/platform-tools/adb"
# adb as a Xiaomi answers it with USB debugging (Security settings), and Install via USB, off.
all=("$@"); at=0
while case "${all[at]}" in -s | -P | -H | -t) true ;; *) false ;; esac; do at=$((at + 2)); done
command=${all[at]}; rest="${all[*]:at+1}"
refused() { echo "java.lang.SecurityException: $1" >&2; exit 255; }
case "$command" in
install)
  apk=${all[-1]}
  echo "Performing Streamed Install"
  case " $rest " in *" -g "*)
    echo "adb: failed to install $apk: Exception occurred while executing 'install': java.lang.SecurityException: You need the android.permission.INSTALL_GRANT_RUNTIME_PERMISSIONS permission to use the PackageManager.INSTALL_GRANT_ALL_REQUESTED_PERMISSIONS flag" >&2
    exit 1 ;;
  esac
  [ "${XIAOMI_INSTALL_VIA_USB:-}" = 1 ] && exec "$REAL" "$@"
  echo "adb: failed to install $apk: Failure [INSTALL_FAILED_USER_RESTRICTED: Install canceled by user]" >&2
  exit 1 ;;
shell | exec-out)
  case "$rest" in
  "input "*) refused "Injecting input events requires the caller (or the source of the instrumentation, if any) to have the INJECT_EVENTS permission." ;;
  "pm grant "* | "pm revoke "* | "appops set "* | "cmd appops set "*) refused "grantRuntimePermission: Neither user 2000 nor current process has android.permission.GRANT_RUNTIME_PERMISSIONS." ;;
  *"settings put secure "* | *"settings put global "*) refused "Permission denial: writing to settings requires:android.permission.WRITE_SECURE_SETTINGS" ;;
  getprop | "getprop;"*)
    # Of a property that comes twice, Orither takes the last.
    "$REAL" "$@"; ended=$?
    printf '[%s]: [%s]\n' ro.product.manufacturer Xiaomi ro.product.brand Redmi ro.product.marketname 'Redmi Note 13' \
      persist.security.adbinstall "${XIAOMI_INSTALL_VIA_USB:-0}" persist.security.adbinput 0
    exit $ended ;;
  esac ;;
esac
exec "$REAL" "$@"
SH
  chmod +x "$STATE/xiaomi-sdk/platform-tools/adb"
}

case "$1" in
plain)
  shell settings put global development_settings_enabled 0
  # Whether adb outlives this is up to the emulator image; the console does.
  shell 'settings put global adb_enabled 0' || true
  sleep 3
  if phone adb shell true > /dev/null 2>&1; then echo "adb still answers"; else echo "adb is gone; control through the console"; fi
  ;;
xiaomi)
  stop_watching
  watch < /dev/null > "$STATE/watch.log" 2>&1 &
  echo $! > "$STATE/watch.pid"
  wrapper
  echo "start the desktop with: ANDROID_HOME=$STATE/xiaomi-sdk"
  ;;
reset)
  stop_watching
  rm -rf "$STATE/xiaomi-sdk"
  phone adb shell true > /dev/null 2>&1 || { echo "adb does not answer: restart the emulator, or turn USB debugging on by hand" >&2; exit 1; }
  shell settings put global development_settings_enabled 1
  shell settings put global adb_enabled 1
  if [ -n "$(shell pm path dev.orither)" ]; then
    shell cmd appops set dev.orither RUN_ANY_IN_BACKGROUND default
    shell cmd appops set dev.orither SYSTEM_ALERT_WINDOW default
  fi
  ;;
*) sed -n '2,16p' "$0"; exit 1 ;;
esac
