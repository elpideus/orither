#!/bin/bash
# Runs the Linux job of .github/workflows/release.yml on this computer, with act (github.com/nektos/act) in Docker, on
# Ubuntu 22.04 as GitHub does. It builds the commit checked out here, not what is uncommitted, and signs and publishes
# nothing. The AppImage, .deb and .rpm land in <testbed>/act/out, what was said in <testbed>/act/linux.log.
#
#   release-linux.sh        about 9 minutes with 10 cores (ORITHER_ACT_CPUS)
#
# act is looked for in PATH and in <testbed>/act/bin. The first run fetches its image, about 1 GB.
set -e
HERE=$(cd "$(dirname "$0")/../.." && pwd)
A=${ORITHER_TESTBED:-$HOME/.cache/orither-testbed}/act
IMAGE=ghcr.io/catthehacker/ubuntu:act-22.04
WORKFLOW=.github/workflows/release.yml
ACT=$(command -v act || echo "$A/bin/act")
[ -x "$ACT" ] || { echo "act is needed: https://github.com/nektos/act" >&2; exit 1; }
mkdir -p "$A"/{pinned,actions,artifacts,cache,config/act}
echo "-P ubuntu-22.04=$IMAGE" > "$A/config/act/actrc"
docker image inspect "$IMAGE" > /dev/null 2>&1 || docker pull -q "$IMAGE"

[ -d "$A/tree" ] || git init -q "$A/tree"
git -C "$A/tree" fetch -q "$HERE" HEAD
git -C "$A/tree" checkout -qf FETCH_HEAD
cd "$A/tree"

# act fetches the whole history of each action by itself, which takes minutes: only the pinned commits are needed.
actions=()
for action in $(sed -n '/^  linux:/,/^  android:/p' $WORKFLOW | grep -oE 'uses: [^ ]+@[0-9a-f]{40}' | cut -d' ' -f2 | sort -u); do
  folder=$A/pinned/${action//\//-}
  if [ ! -f "$folder/.done" ]; then
    rm -rf -- "$folder"; git init -q "$folder"
    git -C "$folder" fetch -q --depth 1 "https://github.com/${action%@*}" "${action#*@}"
    git -C "$folder" checkout -q FETCH_HEAD; touch "$folder/.done"
  fi
  actions+=(--local-repository "$action=$folder")
done

box() { docker ps -aq --filter name=act-Release-Build-for-Linux; }
clear_box() { for one in $(box); do docker rm -f "$one" > /dev/null; done; }
clear_box; trap clear_box EXIT
XDG_CONFIG_HOME=$A/config nice -n 10 "$ACT" workflow_dispatch -W $WORKFLOW -j linux --actor nobody --pull=false "${actions[@]}" \
  --action-cache-path "$A/actions" --artifact-server-path "$A/artifacts" --cache-server-path "$A/cache" \
  --container-options "--cpus ${ORITHER_ACT_CPUS:-10} --memory 11g" > "$A/linux.log" 2>&1 || true
# act 0.2.99 has no place for what upload-artifact 7 hands over ("unknown field mime_type"). That last step fails, and
# act leaves its container, which has the packages.
rm -rf -- "$A/out"
one=$(box | head -1)
[ -n "$one" ] && docker cp -q "$one:$A/tree/out" "$A/out" || { echo "no packages: see $A/linux.log" >&2; exit 1; }
git log --oneline -1; ls -l "$A/out"
