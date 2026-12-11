# Testing on an emulator and a Windows machine

Real phones and real Windows computers are where Orither has to work, and
[tools/testbed](../tools/testbed) recreates both on one Linux computer:

- an **Android 16 emulator with Google Play**, so Play Protect checks apps the way
  it does on people's phones;
- an **isolated Linux desktop session**, so a test copy of Orither never touches
  the real desktop, its sound devices, Bluetooth or a real phone;
- a **Windows 11 virtual machine**, installed unattended from Microsoft's
  evaluation image, with an agent that runs commands in it.

Nothing here reaches a real phone: the emulator has an adb server of its own on
port 5040, and both test computers use only that one.

## The phone

```bash
tools/testbed/android.sh start
```

Creates the emulator the first time (the Android SDK's `emulator` and the
Android 16 Google Play image, about 2 GB), then boots it without a window or
sound. `android.sh adb …`, `texts`, `tap <text>` and `shot <file>` drive it.
The image runs the release's 64-bit ARM app through Android's translation.

To install a build the way people do, from the Files app, and see what Play
Protect says:

```bash
tools/testbed/android.sh scan android/app/build/outputs/apk/release/app-release.apk
```

Play Protect gives a new APK a verdict in seconds: "This app looks safe", "App
scan recommended" (then the script lets it scan), or "Harmful app blocked".
**Never add `READ_SMS` or `RECEIVE_SMS` to the app**: an app that asks for either,
and for nothing else, is blocked as harmful.

## A Linux computer

```bash
tools/testbed/desktop.sh start target/release/orither
```

Runs that build on its own X server (`:96`), session bus and profile, with
PipeWire, BlueZ and `pkexec` cut off. `desktop.sh shot` and `click` look and
click. A build made with `cargo build` loads its UI from the dev server
(`pnpm --dir desktop dev`); `--features tauri/custom-protocol` builds it in.

To try USB setup with a build that has no release yet, start it with
`ORITHER_PHONE_APK=<path to the APK>`.

Its MCP server, as an AI tool starts it, reaches that copy and never the real one, since
the socket is in the test profile's runtime folder. `tools/testbed/mcp.py` drives it and
prints only the shape of what comes back; turn **Let AI tools control Orither** on in that
profile first (`echo true > <profile>/config/dev.orither.desktop/ai-control.json`):

```bash
tools/testbed/mcp.py --call phones_list '{}' -- tools/testbed/desktop.sh mcp target/debug/orither
```

`ORITHER_TESTBED_DISPLAY=97` runs a second session beside one on `:96`.

## A Wireless Monitor

```bash
tools/testbed/monitor.sh start
tools/testbed/monitor.sh allow dev.orither.desktop
tools/testbed/monitor.sh run target/release/examples/spike --board --touch --encoders nvenc,valp,x264
```

The Wireless Monitor adds an output to the desktop, which on the real one would
rearrange the monitors and ask in a dialog there. `monitor.sh` starts a nested KDE
session instead: KWin on a virtual framebuffer with its own Wayland socket, session
bus, PipeWire (WirePlumber's `policy` profile, so no sound cards, cameras or
Bluetooth), portals and permission store, all under `env -i` with scratch XDG
directories. `run` starts a command inside it (`NAME=value` before the command sets
a variable), `shot` takes a screenshot through KWin, `stop` stops only its own
processes. `allow` pre-authorizes an app id in KDE's `kde-authorized` table, so the
portal starts without its dialog; without it the dialog opens in the nested session.
The spike's options and findings are in [wireless-monitor.md](wireless-monitor.md).
`start 1920x1080 2` starts two outputs side by side, for the computer's screens:
`monitor.sh run target/debug/examples/screens 1 3` opens them, puts the pointer on the
second and captures it for 3 s.

To try the monitor and the screens from the phone, link the emulator with a test copy
first (USB setup in `desktop.sh`, which can click), stop it, and start the same build
inside the nested session with that copy's profile, so it stays linked:

```bash
P=~/.cache/orither-testbed/desktop/profile tools/testbed/monitor.sh run env XDG_CONFIG_HOME=$P/config XDG_DATA_HOME=$P/data XDG_CACHE_HOME=$P/cache XDG_STATE_HOME=$P/state ANDROID_HOME=$HOME/Android/Sdk ORITHER_TEST_CABLE=1 target/debug/orither
```

`ANDROID_HOME` lets it find the real adb past the session's shim, and
`ORITHER_TEST_CABLE=1` lets it take the emulator, which has no USB, for a phone on a
cable. Start the test adb server from your own shell (`android.sh adb start-server`)
before this copy does: one it starts runs with the nested session's home, whose key the
emulator does not know. Restarting that server pulls the cable out and plugs it back.

To capture with the GStreamer a released AppImage carries, extract it
(`--appimage-extract`, in a folder of its own) and run the example with that tree's
`usr/lib` on `LD_LIBRARY_PATH` and `GST_PLUGIN_SYSTEM_PATH_1_0`,
`GST_PLUGIN_PATH_1_0`, `GST_PLUGIN_SCANNER_1_0` and a registry of its own, as its
`apprun-hooks/linuxdeploy-plugin-gstreamer.sh` sets them. With `APPDIR` set to the tree
and `ORITHER_CAPTURE_HELPER` naming a copy of `orither-capture` given the bundle's RUNPATH
(`patchelf --set-rpath '$ORIGIN/../lib'`), the capture goes through the helper as it does
in the AppImage.

To decode the captured H.264 on a device (`--dump <dir>` writes it) without installing
an app:

```bash
crates/orither-monitor/examples/decode_probe/decode-probe.sh <file.h264> 1920 1200
```

KWin runs with file capabilities, so its `/proc/<pid>/environ` cannot be read:
`monitor.sh` keeps its pid and checks its socket name instead.

## A Windows computer

Once, about 8 GB and twenty minutes:

```bash
tools/testbed/windows/vm.sh iso
```

```bash
tools/testbed/windows/vm.sh install
```

Then, with `vm.sh serve` running in the background:

```bash
tools/testbed/windows/vm.sh run 'hostname'
```

Files put in `~/.cache/orither-testbed/windows/files` are fetched in the machine
from `http://10.0.2.2:8800/files/<name>`. The machine reaches the test phone's
adb server with `ADB_SERVER_SOCKET=tcp:10.0.2.2:5040` set for Orither, so USB
setup sees the emulator as a plugged-in phone. `vm.sh shot`, `click` and `ui`
(UI Automation by name) look and act; elevated dialogs such as the firewall's
need `click`.

To try a Windows build of this checkout, build it with the UI inside and put it
next to adb:

```bash
cargo xwin build --release --target x86_64-pc-windows-msvc -p orither-desktop --features tauri/custom-protocol
```

Toast notifications need Orither installed with its installer, whose Start-menu
shortcut carries the app id Windows shows them under; take the installer from a
manual run of the release workflow.

The machine uses Windows' 90-day evaluation licence and has no GPU, which makes
it a good test of Orither's software rendering paths too.

## Video that lags

`ORITHER_VIDEO_STATS=1` makes Orither write, every two seconds, how the video
arrives (pictures and key frames a second, bit rate, decoding time, and how far
behind the phone's clock the pictures come), how the window draws it, and the
link's paths with their round trips. `ORITHER_TEST_VIDEO_KBPS=1500` makes it take
video no faster than that, which the phone cannot tell from a slow link, and
`ORITHER_TEST_VIDEO_RTT_MS=100` holds each confirmation back by 60 to 170 ms, as an
uneven round trip over the internet does:

```bash
ORITHER_VIDEO_STATS=1 ORITHER_TEST_VIDEO_KBPS=1500 ORITHER_TEST_VIDEO_RTT_MS=100 tools/testbed/desktop.sh start target/release/orither
```

The emulator's own network throttle (`adb emu network speed`) does not reach the
link, so it is no use for this.

## When the engine dies

The phone's helper dies whenever adbd stops (architecture.md, "When the engine dies"),
and each way it does can be tried on the test phone, with a computer set up over USB
with `ORITHER_PHONE_APK`:

| To try | Run | What should show on the computer |
| --- | --- | --- |
| The engine stops | `android.sh adb -s emulator-5580 shell 'pkill -f "dev[.]orither[.]engine[.]Main"'` | "Orither runs on your phone again: it stopped by itself" |
| Another computer goes wireless | `android.sh adb -s emulator-5580 tcpip 5555`, then `usb` | "…switched your phone's USB debugging to Wi-Fi (adb tcpip)…", then "…back to USB (adb usb)…" |
| USB debugging off | `… shell settings put global adb_enabled 0` | "USB debugging was turned off… Orither turned it on again" |
| Developer options off | `… shell 'settings put global development_settings_enabled 0'`, then stop the engine as above; later set it to 1 | "Developer options are off…", then the engine back by itself |
| Authorizations revoked | Settings › Developer options › Revoke USB debugging authorizations | "…its USB debugging authorizations were revoked. Plug it into this computer once…" |

To make the computer come in through Wireless debugging over the link, as one far from
the phone does, give it an adb server that cannot see the emulator, by starting the
server before Orither with emulator scanning cut short:

```bash
ADB_LOCAL_TRANSPORT_MAX_PORT=5554 ADB_MDNS=0 ~/Android/Sdk/platform-tools/adb -P 5041 start-server
```

and Orither with `ANDROID_ADB_SERVER_PORT=5041`. `ADB_LOCAL_TRANSPORT_MAX_PORT=5581`
instead lets a server see emulator-5580 and no emulator above it.

Things to know:

- The emulator has no USB hardware, so Android turns USB debugging back on within a
  second of it going off ("Failsafe 2: Restoring default USB functions" in the log).
  A phone keeps it off.
- Revoking also drops your own adb's key, and this image adds the host's key back only
  at boot (`ro.boot.qemu.adb.pubkey`). The emulator's console still works then: take
  screenshots with `screenrecord screenshot <folder>` and tap with
  `event mouse <x> <y> 0 1` and `event mouse <x> <y> 0 0` (screen pixels), after
  `auth` with `~/.emulator_console_auth_token`, on `telnet localhost 5580`. To get adb
  back without trusting the revoked key again, start a server with another `HOME`
  (`HOME=<empty folder> adb -P 5043 start-server`: adb ignores `ANDROID_USER_HOME` for
  its key) and allow that key.
- **Two emulators of one image have the same model**, as two phones of one model do.
  Orither tells them apart by its own install: the launch command names the APK's path,
  which Android picks at random for each install, and the computer checks it with
  `pm path dev.orither` before running anything on a phone. Twins started from one disk
  image share that path until Orither is installed again on one of them. All instances
  of one AVD need `-read-only`. Until this check, Orither once ran the helper's launch
  command on another session's emulator, so still keep each test computer's adb to the
  emulators it is meant for.

### Updating the phone's app

To have something to update to, build the phone app posing as a newer version, and a
desktop posing as the same one (its own target folder keeps the real build):

```bash
(cd android && ./gradlew :app:assembleDebug -PoritherVersion=0.5.2)
```

```bash
TAURI_CONFIG='{"version":"0.5.2"}' CARGO_TARGET_DIR=target/v052 cargo build -p orither-desktop --features tauri/custom-protocol
```

Start that desktop with `ORITHER_PHONE_APK=<the 0.5.2 APK>`, and with `ANDROID_HOME`
pointing at a folder whose `platform-tools/adb` only exits 1, so that nothing reaches
the phone but the link: **Settings › Phones** then offers **Update to 0.5.2**, and
the phone's helper installs it. Without the fake adb and with the emulator on the
test server, an app from before this feature is updated over "USB".

### Start by itself

The phone's own adb (architecture.md, "The phone's own adb") is tried with no computer
at all, but the Home screen shows only once a computer is linked. So link a test
computer whose adb is cut off, then stop it: point `ANDROID_HOME` at a folder whose
`platform-tools/adb` only exits 1, which Orither finds first, and give it a state
folder of its own:

```bash
ORITHER_TESTBED=<folder> ANDROID_HOME=<fake sdk> tools/testbed/desktop.sh start <release orither>
```

A debug build of the desktop app wants Vite's dev server; a release build carries its
page. Type the code it shows into the phone, stop it, then on the phone tap **Start by
itself**, turn on Wireless debugging, tap **Pair device with pairing code**, and read the
code with `android.sh texts`. `adb shell cmd statusbar expand-notifications`, then
`android.sh tap "Type the code"`, `input text <code>` and `android.sh tap Send` type it
into the notice. Then:

| To try | Do |
| --- | --- |
| The engine dies | `pkill` it as above, with Wireless debugging on, then off |
| A restart | `android.sh adb -s emulator-5580 reboot` |
| A refused key | Wireless debugging › Paired devices › Orither › Forget, then kill the engine |
| A network Orither does not know | `am force-stop dev.orither`, remove `familiar` from `shared_prefs/helper.xml` with `run-as`, open the app, kill the engine, then tap the notice |

`adb logcat -s Orither` says what the phone did ("the phone's own adb started the
engine"), and adbd's own lines (`adbd_wifi_secure_connect`, `Pairing succeeded` from
`AdbDebuggingManager`) show the connection.

## What these found

- Play Protect blocked Orither 0.1.1 as harmful because of its SMS permissions.
- Opening an app failed silently whenever the phone's helper could not start,
  which on Windows was always, since Windows has no adb.
- **Turn everything on** left notification access off on apps installed from a
  file (Android's restricted settings) and said nothing.
- A pairing link that started the app waited for nothing until it gave up.
- Screen sharing, apps and the camera fell ever further behind whenever the link
  carried less than the phone sent: 26 seconds on a 1.5 Mbit/s link. Video is
  paced now (architecture.md, "Keeping video live").
- The phone's helper died with adbd, and nothing noticed: texts and copying from
  the phone stopped without a word until a feature that needs the helper started it. A computer whose key adbd refused
  over TLS kept being told "wireless debugging did not answer", since adb 37 says only
  "failed to connect".
- The phone's own adb took a refused key for a passing failure, and turned Wireless
  debugging on and off every few minutes for ever; and a kick left over from its last
  start made it try again 3 ms after a failure, turning Wireless debugging back on just
  after it had turned it off.
