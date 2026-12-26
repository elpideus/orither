#!/usr/bin/env bash
# Runs the link between a computer and a phone over networks that are hard on it, and
# measures how long reconnecting takes. Every case is a private internet of
# network namespaces, made without root: nothing leaves this computer or touches its network.
#
#   tools/testbed/link-lab.sh                      every case
#   tools/testbed/link-lab.sh isolated firewalled  only these
#   tools/testbed/link-lab.sh --binary <lab> …     another build, to compare with. One that still
#                                                  linked by code needs this script of its time.
#
# LAB_DEBUG=1 prints every event of both devices, LAB_KEEP=1 keeps their logs, which
# LAB_LOG=orither_link=debug,iroh=debug fills.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
if [[ " $* " != *" --binary "* ]]; then
  cargo build --manifest-path "$root/Cargo.toml" -p orither-link --release --features lab --example lab
  set -- --binary "${CARGO_TARGET_DIR:-$root/target}/release/examples/lab" "$@"
fi
export LAB_DIR=${LAB_DIR:-${TMPDIR:-/tmp}}
exec python3 "$here/link-lab.py" "$@"
