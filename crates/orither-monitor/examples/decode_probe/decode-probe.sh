#!/bin/bash
# Builds DecodeProbe.java into a dex and runs it with app_process on the test emulator
# (tools/testbed/android.sh, adb server 5040), or on a device given by ANDROID_SERIAL.
#   decode-probe.sh <file.h264> <width> <height> [decoder name]
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
SDK=${ANDROID_HOME:-$HOME/Android/Sdk}
OUT=${TMPDIR:-/tmp}/orither-decode-probe; mkdir -p "$OUT/classes"
SERIAL=${ANDROID_SERIAL:-emulator-5580}
adb() { "$SDK/platform-tools/adb" -P ${ANDROID_ADB_SERVER_PORT:-5040} -s "$SERIAL" "$@"; }
javac -q --release 17 -cp "$SDK/platforms/android-36/android.jar" -d "$OUT/classes" "$HERE/DecodeProbe.java" 2>/dev/null \
  || javac --release 17 -cp "$SDK/platforms/android-36/android.jar" -d "$OUT/classes" "$HERE/DecodeProbe.java"
"$SDK/build-tools/36.0.0/d8" --min-api 29 --lib "$SDK/platforms/android-36/android.jar" --output "$OUT" "$OUT"/classes/*.class
adb push -q "$OUT/classes.dex" /data/local/tmp/orither-decode-probe.dex
adb push -q "$1" /data/local/tmp/orither-decode-probe.h264
adb shell CLASSPATH=/data/local/tmp/orither-decode-probe.dex app_process / DecodeProbe \
  /data/local/tmp/orither-decode-probe.h264 "$2" "$3" ${4:-}
adb shell rm -f /data/local/tmp/orither-decode-probe.dex /data/local/tmp/orither-decode-probe.h264
