#!/usr/bin/env bash
# Builds the test app that says which density an app is given, and where: tools/testbed/scale-app/build.sh <out.apk>
# Needs a JDK and the Android SDK (platform 36, build-tools 36.0.0), found through ANDROID_HOME or ~/Android/Sdk.
set -euo pipefail
out=$(realpath -m "${1:?where to write the apk}")
sdk=${ANDROID_HOME:-$HOME/Android/Sdk}; tools=$sdk/build-tools/36.0.0; platform=$sdk/platforms/android-36/android.jar
cd "$(dirname "$0")"
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
javac -nowarn -Xlint:-options -source 17 -target 17 -cp "$platform" -d "$work/classes" src/scale/app/*.java
"$tools/d8" --lib "$platform" --min-api 29 --output "$work" "$work"/classes/scale/app/*.class
"$tools/aapt2" link -o "$work/app.apk" -I "$platform" --manifest AndroidManifest.xml
(cd "$work" && zip -q app.apk classes.dex)
"$tools/zipalign" -f 4 "$work/app.apk" "$work/aligned.apk"
"$tools/apksigner" sign --ks "$HOME/.android/debug.keystore" --ks-pass pass:android --out "$out" "$work/aligned.apk"
echo "Wrote $out"
