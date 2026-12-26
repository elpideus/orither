#!/bin/bash
# A Windows installer of this checkout, built on Linux as release.yml builds it, for the test
# machine only: unsigned, with a version that no release has. cargo-xwin compiles, and NSIS
# under wine packs it (nsis/makensis). It downloads nothing. See docs/testing.md.
#
#   tools/testbed/windows/installer.sh [version]    default: the next patch version, -test.1
# ORITHER_FEATURES=test-usb adds what only a test build may have.
set -euo pipefail
root=$(cd "$(dirname "$0")/../../.." && pwd)
cd "$root"
nsis=${ORITHER_NSIS:-$HOME/.cache/orither-testbed/nsis/nsis-3.11}
plugin=$nsis/../nsis_tauri_utils.dll
for needed in "$nsis/makensis.exe" "$plugin" desktop/src-tauri/adb/adb.exe desktop/src-tauri/adb/NOTICE.txt; do
  [ -f "$needed" ] || { echo "$needed is missing: see \"A Windows installer\" in docs/testing.md" >&2; exit 1; }
done
version=${1:-$(node scripts/version.mjs | awk -F. '{ print $1 "." $2 "." $3 + 1 "-test.1" }')}
target=x86_64-pc-windows-msvc

# The helper is a workspace of its own, so tauri-build's static runtime does not reach it.
ORITHER_VERSION=$version RUSTFLAGS="-C target-feature=+crt-static" \
  cargo xwin build --release --locked --target $target --manifest-path helpers/whatsapp/Cargo.toml
mkdir -p desktop/src-tauri/binaries
cp helpers/whatsapp/target/$target/release/orither-whatsapp.exe desktop/src-tauri/binaries/orither-whatsapp-$target.exe

# Programs load the phone's camera from anywhere, so the runtime is in it too.
RUSTFLAGS="-C target-feature=+crt-static" \
  cargo xwin build --release --locked --target $target -p orither-camera --lib --target-dir target/camera
mkdir -p desktop/src-tauri/camera
cp target/camera/$target/release/orither_camera.dll desktop/src-tauri/camera/

# Tauri's bundler fetches its own NSIS plugin from GitHub for every build made on Linux: it gets
# the copy beside NSIS from a server of this script's own instead.
mirror=$(mktemp -d)
cp "$plugin" "$mirror/"
python3 -I -u -m http.server 0 --bind 127.0.0.1 --directory "$mirror" > "$mirror/log" 2>&1 &
server=$!
trap 'kill $server 2> /dev/null; rm -rf "$mirror"' EXIT
port=
for _ in $(seq 50); do
  port=$(sed -n 's/.* port \([0-9]*\) .*/\1/p' "$mirror/log")
  [ -n "$port" ] && break
  sleep 0.1
done
[ -n "$port" ] || { echo "the local server did not start" >&2; exit 1; }

# Its tools go into the target folder, not the cache every project shares.
config="{\"version\":\"$version\",\"bundle\":{\"useLocalToolsDir\":true}}"
(cd desktop && PATH="$root/tools/testbed/windows/nsis:$PATH" ORITHER_NSIS=$nsis \
  TAURI_BUNDLER_TOOLS_GITHUB_MIRROR_TEMPLATE="http://127.0.0.1:$port/<asset>" \
  pnpm tauri build --runner cargo-xwin --target $target --bundles nsis \
  ${ORITHER_FEATURES:+--features "$ORITHER_FEATURES"} \
  --config src-tauri/adb.windows.conf.json --config src-tauri/sidecar.conf.json \
  --config src-tauri/camera.windows.conf.json --config "$config")

out=target/$target/release/bundle/nsis/Orither_${version}_x64-setup.exe
7z x -y -o"$mirror/unpacked" "$out" > /dev/null
node scripts/check-windows-imports.mjs "$mirror/unpacked"
echo "$out"
