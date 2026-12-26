#!/bin/bash
# Orither's Windows 11 test machine: Microsoft's evaluation ISO, installed unattended into a QEMU/KVM
# virtual machine (autounattend.xml, setup.ps1), with a small agent (agent.ps1) that runs PowerShell
# sent from here in the logged-on session, so windows it opens are on the desktop.
#
#   vm.sh iso                download the Windows 11 Enterprise evaluation ISO (about 8 GB)
#   vm.sh install            create the disk and install Windows (about 20 minutes, unattended)
#   vm.sh start | stop       start the installed machine, or shut it down and wait until it is off
#   vm.sh snapshot [name]    keep the stopped machine's disk as <name> (default: clean)
#   vm.sh restore [name]     put the stopped machine back as it was in <name>; with ORITHER_TESTBED
#                            naming a folder of your own, a machine of your own on the shared snapshot
#   vm.sh serve              the agent's server and file share (run it in the background)
#   vm.sh wait               waits until the machine's agent is asking for work
#   vm.sh run <powershell>   runs PowerShell in the machine and prints what it printed
#   vm.sh ui <powershell>    the same, with Find-UI / Click-UI / Get-Windows / Get-Texts loaded
#   vm.sh admin <powershell> runs PowerShell elevated, through Win+R and the UAC question (prints nothing)
#   vm.sh click <x> <y> [right|middle|double]
#   vm.sh drag <x> <y> <x2> <y2>
#   vm.sh wheel <x> <y> up|down [notches]
#   vm.sh key <keys...>      presses keys (QEMU names: ret, esc, shift-f10…)
#   vm.sh type <text>        types ASCII text (US keyboard)
#   vm.sh shot <file.png>    a screenshot
#
# Files put in $STATE/files can be fetched in the machine from http://10.0.2.2:8800/files/<name>.
# The host is 10.0.2.2 from inside; an adb client there reaches the test phone's adb server with
# ADB_SERVER_SOCKET=tcp:10.0.2.2:5040. ORITHER_VM_SIZE sets the screen (default 1920x1080).
HERE=$(cd "$(dirname "$0")" && pwd)
STATE=${ORITHER_TESTBED:-$HOME/.cache/orither-testbed}/windows
# Where restore finds a snapshot this state folder does not have: the machine installed for everybody.
BASE=${ORITHER_VM_BASE:-$HOME/.cache/orither-testbed/windows}
MON=$STATE/monitor.sock; QMP=$STATE/qmp.sock; DISK=$STATE/disk.qcow2
SIZE=${ORITHER_VM_SIZE:-1920x1080}
ISO_URL='https://go.microsoft.com/fwlink/?LinkId=2382600&clcid=0x409&culture=en-us&country=us'
mkdir -p "$STATE/files"
mon() { printf '%s\n' "$1" | socat - "UNIX-CONNECT:$MON" > /dev/null; }
running() { [[ $(cat "/proc/$(cat "$STATE/qemu.pid" 2>/dev/null)/comm" 2>/dev/null) == qemu* ]]; }
off() { if running; then echo "the machine is running: vm.sh stop first"; exit 1; fi; }
# A new disk on top of a snapshot, which stays as it is. One in this folder is named relative to it.
overlay() { rm -f "$DISK"; qemu-img create -q -f qcow2 -b "${1#"$STATE"/}.qcow2" -F qcow2 "$DISK"; }
boot() {
  if running; then echo "the machine is already running"; exit 1; fi
  # A sound card that leads nowhere, so Windows has speakers and a microphone and the host hears nothing.
  qemu-system-x86_64 -name orither-win -machine q35,accel=kvm -cpu host,hv_relaxed,hv_vapic,hv_spinlocks=0x1fff,hv_time \
    -smp 6 -m 6144 -rtc base=localtime \
    -drive if=pflash,format=raw,readonly=on,file=/usr/share/edk2/x64/OVMF_CODE.4m.fd \
    -drive if=pflash,format=raw,file="$STATE/OVMF_VARS.fd" \
    -drive file="$DISK",format=qcow2,if=none,id=disk,cache=unsafe,discard=unmap -device ide-hd,drive=disk,bus=ide.0,bootindex=1 \
    -device qemu-xhci,id=xhci -device usb-tablet,bus=xhci.0 -nic user,model=e1000e \
    -audiodev none,id=snd -device ich9-intel-hda -device hda-duplex,audiodev=snd \
    -vga none -device VGA,edid=on,xres="${SIZE%x*}",yres="${SIZE#*x}" -display none \
    -monitor unix:"$MON",server,nowait -qmp unix:"$QMP",server,nowait \
    "$@" -daemonize -pidfile "$STATE/qemu.pid"
}
# Mouse and keyboard, sent as the machine's own tablet and keyboard would.
input() {
  python3 -I - "$QMP" "$STATE/screen.ppm" "$@" <<'PY'
import json, socket, sys, time
sock, dump, what, *args = sys.argv[1:]
s = socket.socket(socket.AF_UNIX); s.connect(sock); f = s.makefile("rw")
def cmd(c, **a):
    f.write(json.dumps({"execute": c, "arguments": a} if a else {"execute": c}) + "\n"); f.flush()
    while True:
        r = json.loads(f.readline())
        if "return" in r or "error" in r: return r
f.readline(); cmd("qmp_capabilities")
if what == "type":
    plain = {" ": "spc", "\n": "ret", "\t": "tab", ".": "dot", ",": "comma", "/": "slash", "\\": "backslash",
             "-": "minus", "=": "equal", ";": "semicolon", "'": "apostrophe", "[": "bracket_left",
             "]": "bracket_right", "`": "grave_accent"}
    shifted = {":": ";", '"': "'", "_": "-", "+": "=", "?": "/", "!": "1", "@": "2", "#": "3", "$": "4", "%": "5",
               "^": "6", "&": "7", "*": "8", "(": "9", ")": "0", "<": ",", ">": ".", "|": "\\", "~": "`",
               "{": "[", "}": "]"}
    for ch in args[0]:
        shift = ch in shifted or ch.isupper()
        ch = shifted.get(ch, ch.lower())
        keys = (["shift"] if shift else []) + [plain.get(ch, ch)]
        r = cmd("send-key", keys=[{"type": "qcode", "data": k} for k in keys], **{"hold-time": 20})
        if "error" in r: sys.exit(f"cannot type {ch!r}: {r['error']['desc']}")
        time.sleep(0.03)
    sys.exit()
cmd("screendump", filename=dump)
with open(dump, "rb") as image:
    image.readline(); width, height = map(int, image.readline().split())
def move(x, y):
    cmd("input-send-event", events=[{"type": "abs", "data": {"axis": "x", "value": int(x) * 32767 // width}},
                                    {"type": "abs", "data": {"axis": "y", "value": int(y) * 32767 // height}}])
    time.sleep(0.15)
def button(name, down):
    cmd("input-send-event", events=[{"type": "btn", "data": {"down": down, "button": name}}]); time.sleep(0.08)
move(args[0], args[1])
if what == "click":
    how = args[2] if len(args) > 2 else "left"
    for _ in range(2 if how == "double" else 1):
        name = how if how in ("right", "middle") else "left"
        button(name, True); button(name, False)
elif what == "drag":
    button("left", True)
    x, y, x2, y2 = map(int, args[:4])
    for i in range(1, 11): move(x + (x2 - x) * i // 10, y + (y2 - y) * i // 10)
    button("left", False)
elif what == "wheel":
    for _ in range(int(args[3]) if len(args) > 3 else 3):
        button("wheel-" + args[2], True); button("wheel-" + args[2], False)
PY
}
case "$1" in
iso) curl --fail -L -C - -o "$STATE/win11-eval.iso" "$ISO_URL" ;;
install)
  [ -f "$STATE/win11-eval.iso" ] || { echo "run vm.sh iso first"; exit 1; }
  off
  ls "$STATE"/snap-*.qcow2 2>/dev/null && { echo "remove these snapshots of the machine being replaced first"; exit 1; }
  rm -f "$DISK"; qemu-img create -q -f qcow2 "$DISK" 64G; cp /usr/share/edk2/x64/OVMF_VARS.4m.fd "$STATE/OVMF_VARS.fd"
  rm -f "$STATE/unattend.img"; mkfs.fat -C -n ORITHERTEST "$STATE/unattend.img" 32768 > /dev/null
  mcopy -i "$STATE/unattend.img" "$HERE/autounattend.xml" "$HERE/setup.ps1" "$HERE/agent.ps1" "$HERE/agent.vbs" ::/
  # A removable drive: Windows Setup ignores answer files on fixed disks without a partition table.
  boot -drive file="$STATE/win11-eval.iso",media=cdrom,if=none,id=cd -device ide-cd,drive=cd,bus=ide.1,bootindex=0 \
    -drive file="$STATE/unattend.img",format=raw,if=none,id=ua -device usb-storage,drive=ua,bus=xhci.0,removable=on
  # "Press any key to boot from CD or DVD".
  for _ in $(seq 1 16); do sleep 1; mon "sendkey spc"; done
  echo "Installing. The agent answers once Windows has logged on: vm.sh wait"
  ;;
start) boot ;;
stop)
  running || exit 0
  mon system_powerdown
  for _ in $(seq 1 120); do running || exit 0; sleep 1; done
  echo "still running after two minutes: see vm.sh shot"; exit 1
  ;;
snapshot)
  name=${2:-clean}; off
  [ -e "$STATE/snap-$name.qcow2" ] && { echo "snapshot $name exists already"; exit 1; }
  mv "$DISK" "$STATE/snap-$name.qcow2"; chmod a-w "$STATE/snap-$name.qcow2"; cp "$STATE/OVMF_VARS.fd" "$STATE/snap-$name.vars"
  overlay "$STATE/snap-$name"
  ;;
restore)
  name=${2:-clean}; off
  snap=$STATE/snap-$name; [ -f "$snap.qcow2" ] || snap=$BASE/snap-$name
  [ -f "$snap.qcow2" ] || { echo "no snapshot $name"; ls "$STATE"/snap-*.qcow2 "$BASE"/snap-*.qcow2 2>/dev/null; exit 1; }
  cp "$snap.vars" "$STATE/OVMF_VARS.fd"; overlay "$snap"
  ;;
serve) ORITHER_VM_FILES="$STATE/files" exec python3 -I "$HERE/server.py" ;;
wait)
  until curl -sf http://127.0.0.1:8800/alive | python3 -I -c 'import json, sys; sys.exit(json.load(sys.stdin)["seconds_since_poll"] > 30)'; do
    running || { echo "the machine is off"; exit 1; }; sleep 5
  done
  ;;
run|ui)
  script="$2"
  [ "$1" = ui ] && script="iwr -UseBasicParsing http://10.0.2.2:8800/files/ui.ps1 -OutFile \$env:TEMP\\ui.ps1; . \$env:TEMP\\ui.ps1; $script" && cp "$HERE/ui.ps1" "$STATE/files/"
  python3 -I - "$script" <<'PY'
import json, sys, urllib.request
def call(path, data=None, timeout=None):
    req = urllib.request.Request("http://127.0.0.1:8800" + path, data=json.dumps(data).encode() if data is not None else None,
                                 headers={"Content-Type": "application/json"})
    return json.load(urllib.request.urlopen(req, timeout=timeout))
job = call("/enqueue", {"script": sys.argv[1], "timeout": 300})
result = call("/wait/" + job["id"], timeout=360)
sys.stdout.write(result["output"]); sys.exit(0 if result["code"] == 0 else 1)
PY
  ;;
admin)
  # The byte order mark tells PowerShell 5 the script is UTF-8.
  printf '\xef\xbb\xbf%s\n' "$2" > "$STATE/files/admin.ps1"
  mon "sendkey meta_l-r"; sleep 2
  input type 'powershell -ep bypass -c "iwr -useb http://10.0.2.2:8800/files/admin.ps1 -OutFile $env:TEMP\admin.ps1; & $env:TEMP\admin.ps1"'
  mon "sendkey ctrl-shift-ret"; sleep 5; mon "sendkey alt-y"
  ;;
click|drag|wheel) input "$@" ;;
type) input type "$2" ;;
key) shift; for k in "$@"; do mon "sendkey $k"; sleep 0.15; done ;;
shot) mon "screendump $STATE/screen.ppm" && sleep 0.5 && magick "$STATE/screen.ppm" "$2" ;;
*) sed -n '2,26p' "$0"; exit 1 ;;
esac
