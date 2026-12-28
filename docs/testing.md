# Testing on an emulator and a Windows machine

Real phones and real Windows computers are where Orither has to work, and
[tools/testbed](../tools/testbed) recreates both on one Linux computer:

- **Android emulators from 10 to 17**, with Google Play, so Play Protect checks
  apps the way it does on people's phones;
- an **isolated Linux desktop session**, so a test copy of Orither never touches
  the real desktop, its sound devices, Bluetooth or a real phone;
- a **Windows 11 virtual machine**, installed unattended from Microsoft's
  evaluation image, with an agent that runs commands in it.

Nothing here reaches a real phone: the emulators have an adb server of their own on
port 5040, which takes no USB phone, and both test computers use only that one.

## The phones

```bash
tools/testbed/android.sh a17 start
```

Creates the emulator the first time (the Android SDK's `emulator` and the image,
1 to 2.5 GB), then boots it without a window or sound. Without a name it is `a16`
(or `$ORITHER_TESTBED_PHONE`).

| Name | Android | Image | Port | The release's arm64 app |
| --- | --- | --- | --- | --- |
| `a17` | 17 (API 37.2) | Google Play | 5582 | runs |
| `a16` | 16 | Google Play | 5580 | runs |
| `a13` | 13, the first with restricted settings | Google Play | 5584 | does not: build with `-PoritherAbi=x86_64` |
| `a11` | 11, the first with Wireless debugging | Google APIs (Play's needs a licence of its own) | 5586 | runs |
| `a10` | 10, the oldest Orither supports | Google Play | 5588 | does not: build with `-PoritherAbi=x86_64` |

`a17-root` and so on are the same Android without Play, where `adb root` works.
Sessions beside each other set `ORITHER_TESTBED_ADB_PORT` (their adb server) and
`ORITHER_TESTBED_EMULATOR_PORT`; another port than the phone's own gets an AVD of
its own. To queue for the computer's memory, run the emulator in the foreground with
`run` under a limiter, and `wait` for it elsewhere.

Every emulator has a `netsimd` (the process behind its Wi-Fi) of its own, with its
log under the testbed's folder and stopped at 50 MB; `stop` ends it with the
emulator. Emulators that share one go down together when it does: an emulator
crashes when its `netsimd` ends.

`android.sh a17 adb …`, `texts`, `tap <text>` and `shot <file>` drive it. With USB
debugging off there is no adb; the emulator still takes `tapxy <x> <y>`, `swipe`,
`type <text>`, `key back`, `home` and `recents`, `shot`, and `console` commands such
as `sms send 5550100 Hi`, `gsm call 5550100` and `kill`. Console swipes scroll apps
and pull down the shade, but Android's navigation gestures ignore them, so go home
with `key home`. `key` goes over the emulator's gRPC port, its own port plus 3000,
with the token in the emulator's discovery file.

To install a build by hand, from the Files app, and see what Play Protect says:

```bash
tools/testbed/android.sh scan android/app/build/outputs/apk/full/release/app-full-release.apk
```

Play Protect gives a new APK a verdict in seconds: "This app looks safe", "App
scan recommended" (then the script lets it scan), or "Harmful app blocked".
**Never add `READ_SMS` or `RECEIVE_SMS` to the app**: an app that asks for either,
and for nothing else, is blocked as harmful.

A worktree has no `android/local.properties`, so a build of the app there wants
`ANDROID_HOME=$HOME/Android/Sdk`. Photos put on a phone with `adb push` stay pending,
and Orither does not list them, until
`adb shell content call --uri content://media --method scan_volume --arg external_primary`.

The script hands the APK over with adb, and Play Protect treats that differently from
a download. A good verdict here says nothing about a browser's download: there the full
edition is refused for the services in its manifest, which is why there is a basic one.

`android.sh record <folder>` saves each new screen as a
picture, with its words, while someone or something works the phone.

`tools/testbed/restrict.sh plain` turns Developer options and USB debugging off, as
on most people's phones; `restrict.sh xiaomi` imitates what a Xiaomi refuses (its
header says which parts are real); `restrict.sh reset` undoes either.

The link has to be tried on a running Android too: `tools/testbed/phone-link.sh` does it on a
phone that is already linked. `restarts <orither build>` force stops and opens the app 30 times,
`network <orither build>` takes Wi-Fi and then mobile data away and gives both back, `closed` leaves
the computer's Orither shut for a while, `idle` asks the phone for something in light and in deep
idle, and `reboot` restarts a phone set up over `cable.py` with the cable out. Its header says what
each passes on. `link-lab.sh` covers the networks themselves. Give the emulator an x86_64 build of
the app: the arm64 one runs through a translator, where a process the app starts can hang before it
runs, which looks like a fault of the link and is not one on a phone, as far as anybody has seen.

What the two gave on 24 and 25 December 2026, on the Android 16 emulator, the computer on the same
machine. "Old" is 0.6.5 on both ends, "new" what was merged that night, but for the
translated column, which is the link's branch of that evening. The machine was busy with other work
(load 16 to 35) while the starts and the new build's network runs were timed: tenths of a second
mean nothing here.

| | old, x86_64 app | new, x86_64 app | old, arm64 app, translated | new, arm64 app, translated |
| --- | --- | --- | --- | --- |
| starts that left a process hung | 0 of 30 | 0 of 10 | 21 of 30 | 10 of 10 |
| starts with no link after them | 0 of 30 | 0 of 10 | 2 of 30 | 0 of 10 |
| connected after a start, 10 starts | median 2.4 s, 2.0 to 4.1 | median 2.2 s, 1.0 to 3.5 | not timed | 0.7 to 23 s |
| network gone and back: stayed disconnected | 0 of 6 | 0 of 6 | 4 of 6 | 0 of 4 |
| network gone and back: connected after | 3 to 5 s | 2 to 4 s | 9 and 16 s, the two that did | 2 to 5 s |

**The two "translated" columns are not phones.** A phone runs the arm64 app on an arm64
processor. They are here because they show what the translator does, and that the new code
gets out of it.

With a link made by 0.6.5 and one side updated, three network runs each way were all back: after 2,
2 and 20 s with the new app and the old computer, after 2, 4 and 3 s with the old app and the new
computer. In the 20 s run the new app replaced its endpoint just as the computer was getting
through. With that fixed (056eaeb), ten runs with the new app and the 0.6.5 computer were all back
after 2 to 6 s, median 4, at a load of 22 to 31, with no endpoint replaced on either side.

The same night the new build's phone, set up over `cable.py`, was restarted five times with the
cable out: the helper was back 9 to 13 s after the PIN, every time.

On 25 December, with 48a57c2 on both ends: after 10 minutes with the computer closed the phone had
replaced no endpoint, and the reopened computer had it back 0.9 s after its first call. After 5
minutes in light idle and 5 in deep idle a request was answered in under 50 ms and a notification
shown in 0.7 s, as when awake. A 20 MB file reached the computer whole in 1.5 s; mobile data went
off only after it had arrived, so whether a transfer survives that is not shown. A 50 MB file is more
than the emulator bears: its `netsimd` panicked and the emulator aborted.

With eb3f8a1, on a wiped phone with Wireless debugging off, the cable going in to "Start using
Orither" took 19, 19 and 21 s, each question answered the moment it showed: the phone asked to allow
USB debugging at once, the computer offered "Set up my phone" 4 to 5 s in, the phone asked about
Wireless debugging on this network 8 s after that, and 7 s later it was ready. The emulator has
USB debugging on from the start: a person turns that on first.

### The phone's screens, in any state

Debug builds can show Orither's screens on a stand-in phone, with no computer and no
maker's phone (`src/debug/…/stage/`):

```bash
adb shell am start -S -n dev.orither/.stage.StageActivity --es scene left --es brand xiaomi --es guide all
```

`scene` is a state from `StageActivity.kt`: a phone without a computer (`first`, `charges`,
`plugged`), with one (`ready`, `busy`, `stopped`, `starting`, `several`, `away`), with a computer of every form
(`fleet`, from `FakeLooks.kt`), or with something
missing (`left`, `leftovers`, `elsewhere`, `restarted`, `refused`, `file`, `basic`, `plain`, `developer`). `brand` is the maker
whose words and drawings to use, `guide` what to open the guide for (`all`, or an id such as
`touch`), `found` what "Check the connection" finds (a name of `Finding`), and `--ei comes 2000`
has the computer answer after two seconds. These are `--ez … true`: `new` (just linked),
`cabled` (set up by a cable before), `setup` (plays a setup), `calm` (without the phone's own colours), and `forgetful`, which comes back
from every page of Settings with nothing done. The scenes `showcase`, `showcase-busy` and `showcase-first` are for pictures of
the app, with one computer and nothing private. Two more activities stand beside the stage: `.stage.StartActivity` is the same
behind the splash, which shows after `am force-stop dev.orither`, and `.stage.PickerActivity` is the choice of a computer over
whatever app is in front. In both, and on the stage, `--ei ready 2000` is a phone that knows nothing yet for two seconds: the splash
stays that long, and the sheet has its skeleton. `Previews.kt` has every part in light, dark and large text
for Android Studio. The accessibility checks of every screen (names, target sizes,
contrast, text at 200%) run on an emulator:

```bash
(cd android && ./gradlew :app:assembleFullDebug :app:assembleFullDebugAndroidTest)
apks=android/app/build/outputs/apk
tools/testbed/android.sh a16 adb install -r $apks/full/debug/app-full-debug.apk
tools/testbed/android.sh a16 adb install -r -t $apks/androidTest/full/debug/app-full-debug-androidTest.apk
tools/testbed/android.sh a16 adb shell am instrument -w dev.orither.test/androidx.test.runner.AndroidJUnitRunner
```

Not with Gradle's `connectedFullDebugAndroidTest`: its test engine takes no other port, starts an adb server on 5037,
which is the real phones', and then says that all went well without having run a test. The checks expect the
emulator's own density: with another one a row can end just at the edge of a list, and they take what is left of it
for a thing without a name.

## A Linux computer

```bash
tools/testbed/desktop.sh start target/release/orither
```

Runs that build on its own X server (`:96`), session bus and profile, with
PipeWire, BlueZ and `pkexec` cut off. It runs under `bwrap` (required), which keeps
it off three devices that PipeWire and BlueZ do not cover: it sees no camera (the
real Orither's virtual one is found by its name), it cannot open `/dev/uinput` (a
touchpad made there moves the real pointer) and it cannot open Bluetooth sockets. So
the camera, the pinch gesture and Bluetooth cannot be tried here. An AppImage unpacks
itself for this, into the state folder. `desktop.sh shot`, `click`, `type` and `key`
look and act. The session has no notification
service, so `notifyd.py` is one: `desktop.sh notes` lists what was shown and
`desktop.sh note-click <id>` clicks one. `notifyd.py hold yes`, run in the session, makes it say that
it holds notifications back, as KDE does while a screen is shown, and `hold no` ends that. Links and files the app opens are not
opened: they are listed in `desktop/opened.log` in the state folder. Its home folder is
`desktop/profile/home`, so what it saves and what its file chooser shows are not yours.
A build made with `cargo build` loads its UI from the dev server
(`pnpm --dir desktop dev`); `--features tauri/custom-protocol` builds it in.

To try USB setup with a build that has no release yet, start it with
`ORITHER_PHONE_APK=<path to the APK>`.

Its MCP server, as an AI tool starts it, reaches that copy and never the real one, since
the socket is in the test profile's runtime folder. `tools/testbed/mcp.py` drives it and
prints only the shape of what comes back; turn **Let AI tools use Orither** on in that
profile first (`echo true > <profile>/config/dev.orither.desktop/ai-control.json`):

```bash
tools/testbed/mcp.py --call phones_list '{}' -- tools/testbed/desktop.sh mcp target/debug/orither
```

`ORITHER_TESTBED_DISPLAY=97` runs a second session beside one on `:96`.

### Setting a phone up over its cable

Setup sees phones on USB, and an emulator is not on USB. `ORITHER_TEST_USB=<folder>` has Orither read
its list of USB devices from a folder made like `/sys/bus/usb/devices` instead. **Set it in every test
that opens the linking screen**: without it, a test copy lists the real phones plugged into this
computer.

`tools/testbed/usb_phone.py` makes such a folder and plays the phone on it, by maker, with its
refusals and questions (its own help lists them). There is no Orither on it, so it goes as far as
"Link it to this computer".

`tools/testbed/scale-app` is an app for the windows of apps: it fills its display to a red frame,
draws a square of 100 dp by each density that Android gives an app, green where that is the
window's own, marks where a tap lands, and turns when its bottom is tapped, on the left upright
and on the right on its side. Everything goes to `adb logcat -s Scale`, too:

```sh
tools/testbed/scale-app/build.sh /tmp/scale.apk
```

`ORITHER_TEST_PHONE_DENSITY=scale.app` has Orither on the computer give it the density of the
phone's own screen, as it does for Instagram: all squares are green and as large as each other then.

For the rest, `tools/testbed/cable.py` is the cable between Orither and an emulator:

```bash
export ORITHER_TESTBED_ADB_PORT=5041                    # the emulator's and your own commands' adb server
tools/testbed/android.sh run &
tools/testbed/cable.py run --adb 5040 &                 # Orither's adb server is another one
ORITHER_TESTBED_ADB_PORT=5040 ORITHER_TEST_USB=~/.cache/orither-testbed/usb-cable/usb tools/testbed/desktop.sh start <orither>
tools/testbed/cable.py in                               # plugged in
tools/testbed/cable.py out                              # pulled out, and checked
tools/testbed/cable.py stall                            # in, but nothing passes
tools/testbed/cable.py out --after 20                   # pulled out once 20 MB more are on the phone
tools/testbed/cable.py out --at "--method link" --wait 0.3   # pulled out 0.3 s after that command went to the phone
```

A second phone gets a cable of its own beside the first, in the same list of USB devices; the header
of `cable.py` has the two commands. Both can be plugged in at once or one after the other.

`run --speed 30` makes it as slow as USB 2. An emulator otherwise takes the whole app in 0.2 seconds, and
no test pulls the cable out in the middle of the install.

`desktop.sh` offers the key every emulator already trusts (`ADB_VENDOR_KEYS`), so the emulator
never asks "Allow USB debugging?". To have it ask, as a phone does, start the computer's adb
server yourself before Orither does, with that variable unset and an empty `HOME`.

**Never pull the cable out in another way.** `adb disconnect` leaves an emulator listed, and an emulator
registers itself, each time its adbd starts, with the server at its `ANDROID_ADB_SERVER_PORT`. If that is
Orither's, adb is back on the phone behind the test's back, and a helper that "came back without the
cable" came back over adb. That happened on 24 December 2026. `cable.py out` and `cable.py check out` ask
that server from outside, and end with 1 if it still lists an emulator or a command still reaches it.

How the helper was started stands in Orither's log: "starting the helper over the cable" or "the phone let
this computer in over Wireless debugging". What only a wiped emulator (`-wipe-data`) shows: the steps,
"Allow USB debugging?", Android's question about the Wi-Fi, and a phone with a PIN after a restart.

One phone, linked twice: link it, remove the app from outside (`adb shell pm uninstall dev.orither`) with
the cable in, and set it up again. The log then says "… is the phone that was … before", and `peers.json`
has one phone. An emulator started with `-wipe-data` is a phone that was reset: it keeps its serial number
and has to stay a second one.

Two computers for one phone, each with a state folder, a screen, an adb server, a cable and a name of
its own. The emulator keeps to a third adb server, as above. Link one after the other, each by its own cable:

```bash
for pc in "home 97 5042 5672" "work 98 5043 5674"; do
  read -r name display adb port <<< "$pc"
  export ORITHER_TESTBED=~/.cache/orither-testbed/$name ORITHER_TESTBED_DISPLAY=$display ORITHER_TESTBED_ADB_PORT=$adb
  tools/testbed/cable.py run --dir "$ORITHER_TESTBED/usb-cable" --adb "$adb" --port "$port" &
  ORITHER_TESTBED_NAME=$name-pc ORITHER_TEST_USB=$ORITHER_TESTBED/usb-cable/usb tools/testbed/desktop.sh start <orither>
done
tools/testbed/cable.py in --dir ~/.cache/orither-testbed/home/usb-cable
```

Start the relays before Orither, and plug in once Orither runs. For two versions side by side, build the
computer with `TAURI_CONFIG='{"version":"0.7.1"}'` and the phone's app with `-PoritherVersion=0.7.1`, and
give each computer its own app with `ORITHER_PHONE_APK`. How long a computer that vanished keeps the
others waiting shows with `kill -STOP <its pid>`. The camera, the trackpad and second screens cannot be
tried so, as said above.

To try a computer with no network, run the session in a network namespace with loopback only
(`unshare -rn`), and carry adbd's port into it over a Unix socket. On the phone, airplane mode.

To try an update, both sides can pose as another version: `TAURI_CONFIG='{"version":"0.7.0"}'` for
`cargo build`, `-PoritherVersion=0.7.0` for Gradle. Link a pair of the older version first, change some
settings on both sides, keep the profile's folder and the emulator's state (`avd snapshot save` in its
console), and start the new one on them. From 0.7.0 on such an update keeps everything.

### The clean start

A profile or a phone that an older version than 0.7.0 filled starts afresh, once (architecture.md, "The
clean start"), and so does every test profile made before the clean start was there. To keep one, write its
mark first: `echo 1 > <profile>/data/dev.orither.desktop/data-form`. To have it again, delete the mark.

To try an update from an old version, link the two old sides first, put a file of your own beside each thing
that goes, then swap the program and let the new setup update the phone over `cable.py`. The old app needs
the signing key of the new one, or Android refuses the update. To kill the clean start in the middle, give it
much to delete, some 100000 empty files in `apps` of the data folder or in `files/link` on the phone, and
`kill -KILL` it while they go.

Tried on 25 December 2026 with the published 0.6.5 AppImage and, in the Windows machine, 0.6.5 built from its
tag; its app with the test key on the Android 16 emulator; then builds posing as 0.7.0 and 0.7.1:

| | Linux | Windows |
| --- | --- | --- |
| Gone | the linked phone, the computer's identity, settings, both WhatsApps' data, icons and pictures, the menu's entry for Clock | the same, with the helper and `--mcp` of 0.6.5 running until the installer ended them |
| Left | `opened`, Downloads, Pictures (with a link to them in `whatsapp-client`), a file and a menu entry of one's own beside Orither's | the same (the link a junction), and "start with the computer" |
| On the phone, before the link | the old computer, keys and settings; the 7-day limit as it was before 0.6.5 turned it off (seen on Windows only: on Linux the limit had been kept); the grants stayed | |
| Linked by cable, in one go with the update | yes, and the old helper replaced | yes |
| 0.7.1 over it, no cable | identity, phone, settings and WhatsApp's store kept, the phone's app updated over the link | the same, but there was no WhatsApp store |
| Killed in the middle, started again | killed while signing out and while deleting: afterwards as without a kill | killed while deleting, over data of 0.7.1 without its mark: whole and new |

Killed in the middle on the phone, the app was whole and new at its next start. A file that another program
held for 14 s on Windows only made the first start wait; one that cannot be deleted at all ends in a message
and in no half-new Orither. WhatsApp's servers were out of reach throughout: signing out was seen with the
stand-in only.

## The window without a phone

`pnpm --dir desktop dev` serves the window's UI alone. In a browser it runs against a
pretend phone (`desktop/src/dev/`), so every page and state can be looked at with nothing
linked. The address picks what is pretended, and flags combine (`?light&many`):

| Flag | What it shows |
| --- | --- |
| `dark`, `light`, `pink`, `scheme=<name>` | A desktop's colours, by the names in `schemes.json`. Without one, Orither's own. |
| `one`, `away`, `empty`, `many` | One phone; the phone away; nothing on it but apps (`empty=all`: no apps either); crowded lists with long names. |
| `slow`, `slow=<ms>` | Answers and pictures that take 2.5 s, or as long as it says: the splash while it waits, and every skeleton. The splash shows once in a tab, so open another to see it again. |
| `fleet` | A phone of every form and brand that is drawn differently, from `looks.ts`: with and without a cut-out, foldables, a tablet, and one that has said nothing. |
| `off`, `turnedoff`, `basic`, `old` | What the phone allows: much switched off; switched off by the person; the downloaded app; an app that does not know `access`. |
| `pair`, `cable=<state>`, `brand=<maker>` | The linking screen; what the cable sees, by the names in `cable-states.json`. |
| `afresh`, `trouble=<reason>`, `firewall` | With `pair`, why no phone is linked after the clean start (`afresh=listed`: with WhatsApp's linked devices to look at); what "Check the connection" finds, by the reasons in `diagnoses.json`, or `silent` for a phone that is connected and never answers; Windows keeping phones out (`firewall=all`: on every network). |
| `wa=native`, `wa=many`, `wa=link`, `wa=code`, `wa=web` | Orither's own WhatsApp client, linked, with a long chat, or linking by QR code or typed code; or WhatsApp Web chosen. Without one, the client's first page. |
| `audio=none`, `failed`, `another`, `microphone`, `slow` | Where a call's sound can be heard. |
| `windows`, `windows=nocable` | What the phone's microphone, speaker and camera are on Windows, with a virtual cable and without one. |
| `screens`, `screens=ask`, `=watched`, `=allowed` | A computer that asks before a phone sees its screens, as on Windows: nobody yet, the question, the line while a phone watches, and a phone that may for good. Without it, as on Linux, none of it shows. |
| `ask`, `ring`, `clicks`, `update=<phase>`, `updatefails` | An AI tool's question; a call; a phone that refuses clicks; an update. |

In the browser's console `callRings()`, `smsArrives()`, `noteComes()`, `goesAway()`, `joins()`,
`aiAsks()`, `wantsScreens("work")`, `waArrives()` and the rest of `pretend` in `phone.ts` let something happen
while the page is watched. The window itself is WebKitGTK on Linux and WebView2 on
Windows, so look at a change once in the real app too.

Photos and Files have things of every kind (`things.ts`): a film, a sound, a PDF, a HEIC that only the phone
can read, one that nobody can and one that was deleted meanwhile. `many` has 9,000 photos, a folder with 2,000
files and 5,000 contacts. `speed=2` has files that are dragged out come with 2 MB a second. Files dragged in are an event of the
window: `__TAURI_INTERNALS__.invoke("plugin:event|emit", {event: "tauri://drag-enter", payload: {paths, position}})`,
then `drag-over` and `drag-drop`.

Motion is judged on film, not in pictures: record the test session
(`ffmpeg -f x11grab -framerate 60 -i :96`) and look at the frames one by one. Slow the browser's CPU down
six times in its developer tools, and measure with a production build, since React's development build
takes four to six times as long to put up a page. Try "reduced motion" as well: only fades may be left.

On the phone, slow Android's animations down on an emulator (`settings put global animator_duration_scale 5`), film
it with `screenrecord` and lay the frames next to each other (`ffmpeg -vf "fps=5,scale=250:-1,tile=7x2"`). With the
scale at 0 there may be no frame between the old page and the new one. Set it back to 1 afterwards.

## Dragging between Orither and other programs

A browser shows none of it, as the desktop carries the drag. In a `desktop.sh` session any GTK window with
`drag_dest_add_uri_targets` can be the other program, and `xdotool mousedown`, some thirty `mousemove`s and
`mouseup` the hand. Look at the file it was given, not only at the picture.

Wayland needs the nested KWin of `monitor.sh`, with Orither behind the same `bwrap` line as in `desktop.sh`. Its
pointer is moved through KWin's own EIS server (`org.kde.KWin.EIS.RemoteDesktop.connectToEIS` on the session's bus,
with libei), since xdotool reaches only X11. Move in small steps, and wait half a second before letting go: the
other program first has to answer. Try each of these on both:

- a photo out, several files out, and a film that takes longer than the hand holds: let go too early, and drag again;
- a small file onto a step of the path, which the desktop carries, and a large one onto a folder, which the page does;
- a folder with folders in it from the other program into Files and into Photos;
- the phone's app stopped while a file comes.

## Orither's own WhatsApp client

With its stand-in: WhatsApp may ban a real account for a client like this one, so
[a try on one](#a-try-on-a-real-whatsapp-account) is its owner's decision. A debug build started with
`ORITHER_DEV_WHATSAPP=stand-in` runs the client against `native/stand_in.rs` in place of
the helper. Nothing reaches WhatsApp, and the real
helper opens no profile the stand-in has made. It links by itself a few seconds after the code
shows, and has what goes wrong with the real one: people under two ids, a history in
parts that repeats old counts, messages missed meanwhile and partly read on the phone, an
album, voice messages in a row, videos, a file nobody has any more, and a message that
cannot be read at first.

Start it with `desktop.sh`, which ticks the box in every new profile and lets the test copy
find none of WhatsApp's servers. To try what a new person sees, write `{}` to
`config/dev.orither.desktop/whatsapp-client.json` in the profile before its first start.
`monitor.sh` blocks no servers, and WhatsApp Web chosen there is the real page. A profile
that ever opened WhatsApp Web (`whatsapp-web` in its data) loads it at each start while Web
is chosen, so begin a new one.
Stop and start it again on the same profile to see what waited: the counts rise, and no
notification comes. Sound and video need the real window, since WebKitGTK plays them
otherwise than a browser. The AppImage carries another WebKit and GStreamer than the
system's, and at least one fault showed only there, so try them on its libraries too:
extract it, set `APPDIR` and what its `apprun-hooks` set, and start the debug build with
`usr/lib` on `LD_LIBRARY_PATH`.

The stand-in's own clip is 33 KB, and both engines once played it well while they broke
nearly every film of a few megabytes. So after a change to playing, try files of real
sizes: `ORITHER_DEV_WHATSAPP_VIDEO` and `ORITHER_DEV_WHATSAPP_SOUND` name a file that the
stand-in then sends in place of its own (3 to 100 MB, and 20 minutes of sound). "It plays"
is not enough: draw each frame's number on it, and compare pictures of the window with the
frames that `ffmpeg` decodes, also after moving. Set `http_proxy` once as well.

A profile keeps the choice of Orither's own client. Before a release build runs on a
profile the stand-in used, remove `whatsapp-client.json` and the `whatsapp-client` folders
(on Windows under both `%APPDATA%` and `%LOCALAPPDATA%`, in `dev.orither.desktop`): a
release build knows no stand-in and starts the real helper.

### A try on a real WhatsApp account

Only when the account's owner asked for it, knows that WhatsApp may block the account, and
chose the chats. The helper's guard (`helpers/whatsapp/src/guard.rs`) then lets messages
go to those chats and to nobody else. The chats' ids are private: keep them in a file of
your own, never in this repository.

```bash
export ORITHER_TESTBED=~/.cache/orither-testbed/real ORITHER_TESTBED_DISPLAY=94
export ORITHER_TESTBED_WHATSAPP_WHO="A test of Orither:"          # each text begins with it
(umask 077; mkdir -p $ORITHER_TESTBED; : > $ORITHER_TESTBED/chats)  # empty: nothing may be sent
export ORITHER_TESTBED_WHATSAPP=$ORITHER_TESTBED/chats
export ORITHER_TESTBED_WHATSAPP_HELPER=$PWD/helpers/whatsapp/target/debug/orither-whatsapp
tools/testbed/desktop.sh start target/debug/orither               # debug builds, both
tools/testbed/whatsapp.py link; tools/testbed/whatsapp.py code     # to scan with the phone
tools/testbed/whatsapp.py find "The chat's exact name"            # its ids, if just one has it; a group's people
```

Write the ids into the list, all of a person's, since they go by two. The list is read once,
so `desktop.sh stop` and `start` again. Then `whatsapp.py status` says how many chats are
allowed, and `prove` asks for two things the guard must refuse. `whatsapp.py --help` has the
rest, and the limits it keeps: slowly, few a day, and fewer to a person than to a group.
`left` counts every stanza the helper sent, by kind and by whether it went to an allowed chat,
and what it refused. It names what other people were told, and calls apart. The helper's log
has no names, numbers or words of either.

At the end, `whatsapp.py unlink` takes the copy off the phone's list of linked devices. Look
there, stop the session, and delete the folder `ORITHER_TESTBED` names.

The library sends some things by itself, which the guard does not hold back: to whoever wrote
a message or a status post, also in other chats, that it reached this computer (as a device
nobody is looking at), or that it could not be read here and is wanted again; to WhatsApp, this
link's keys and questions about the account; and after a message to a person, a token that lets
them answer. Nothing says that the person is online, or has read anything, and a caller is not
told that the call reached this computer. Contacts with WhatsApp's security notifications on
may see that the security code changed, when the copy is linked and again when it is unlinked.

`desktop.sh` starts nothing if the list can be read by others or the helper has no guard, and
only the helper finds WhatsApp's servers. Orither itself finds one, `pps.whatsapp.net`, from
which it fetches people's pictures. WhatsApp Web stays blocked.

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

To see that a phone cannot click in the dialog about itself, its trackpad has to work before the
dialog comes: `allow` the app, have the stand-in `ask input open {"ask":true}`, and take the leave
back with `SetPermission … "['no']"`, the call that `allow` makes with `yes`. The input's session keeps its restore token, and
`screens` then brings the dialog up, with the stand-in's `after` steps as the taps.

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
emulator does not know. Restarting that server pulls the cable out; it knows only the
emulators `android.sh` tells it of, so the next `android.sh adb devices` plugs it back.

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

### The phone's camera in PipeWire

```bash
cargo test -p orither-desktop --lib --no-run    # prints the program's path
tools/testbed/monitor.sh start
tools/testbed/monitor.sh run <that program> --ignored the_camera_is_listed_once
```

That session's PipeWire has no camera, and must not get the real one. The test has it list a node
that opens nothing in its place, and sees it come, give way to another program's, come back and
go. It refuses to run outside the testbed. Do not take PipeWire's own `videotestsrc` for it:
PipeWire 1.6.12 aborts as that is taken away.

What it cannot show takes a computer with v4l2loopback, and the camera on in Orither:

- `wpctl status` has one "Orither Camera" under Video, Sources, also after `systemctl --user
  restart wireplumber`, and none once the camera is off.
- Discord lists it and shows the phone's picture. The phone films only then, not while Discord's
  settings merely list it, and stops within about 10 seconds.
- With another phone, whose pictures have another size, the picture comes the second time too.

## A Windows computer

Once, about 8 GB to download and half an hour (`serve` runs in the background, and
`wait` returns when Windows is ready):

```bash
tools/testbed/windows/vm.sh iso
```

```bash
tools/testbed/windows/vm.sh install
```

```bash
tools/testbed/windows/vm.sh serve
```

```bash
tools/testbed/windows/vm.sh wait && tools/testbed/windows/vm.sh stop && tools/testbed/windows/vm.sh snapshot
```

That keeps the fresh machine as `clean`, and `vm.sh restore` puts it back. Then, to use it:

```bash
tools/testbed/windows/vm.sh start
```

```bash
tools/testbed/windows/vm.sh run 'hostname'
```

`ORITHER_TESTBED=<a folder of your own> vm.sh restore` makes a second machine on the same
snapshot, for another agent or another task, with the same variable set for every other
command. One `serve` runs at a time (port 8800), so stop it with the machine. Never remove or
change a snapshot another machine is made on.

The account is `tester`, an administrator, as on most home computers, and there is a second
one, `Zoë Rossi`, whose name has a space and a letter outside ASCII, to try paths with. To
log on as it from then on (not tried yet):

```bash
tools/testbed/windows/vm.sh admin '$k = "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon"; Set-ItemProperty $k DefaultUserName ("Zo$([char]0xEB) Rossi"); Set-ItemProperty $k DefaultPassword "orither-test"; Set-ItemProperty $k AutoAdminLogon 1; Restart-Computer -Force'
```

`vm.sh shot`, `click`, `drag`, `wheel`, `key`, `type` and `ui` (UI Automation by name) look
and act; `admin` runs PowerShell elevated through the UAC question, and elevated dialogs
such as the firewall's need `click`. Windows in this machine cannot resolve WhatsApp's
names (setup.ps1 writes them into its hosts file), so WhatsApp is never asked anything.

Files put in `~/.cache/orither-testbed/windows/files` (or your folder's) are fetched in the
machine from `http://10.0.2.2:8800/files/<name>`. The machine reaches the test phone's adb
server with `ADB_SERVER_SOCKET=tcp:10.0.2.2:5040` set for Orither, so USB setup sees the
emulator as a plugged-in phone. A release build writes no log, so start it with its output
redirected:

```bash
tools/testbed/windows/vm.sh run '$env:ADB_SERVER_SOCKET="tcp:10.0.2.2:5040"; $env:RUST_LOG="info"; Start-Process "$env:LOCALAPPDATA\Orither\orither.exe" -RedirectStandardOutput "$env:USERPROFILE\orither.log" -RedirectStandardError "$env:USERPROFILE\orither.err"'
```

To try a Windows build of this checkout, build it with the UI inside and put it
next to adb:

```bash
cargo xwin build --release --target x86_64-pc-windows-msvc -p orither-desktop --features tauri/custom-protocol
```

### The cable, with adb's server on Windows

`cable.py` on Linux, and `vmcable.ps1` in the machine to carry it in: Orither's own adb, the one
the installer ships, then holds the test phone as it holds one on a real PC, and a `test-usb`
build lists it through `ORITHER_TEST_USB`. The phone does not know that adb's key, so it asks
"Allow USB debugging?"; tick "Always allow", or it will not let the computer in over Wireless
debugging later.

```bash
tools/testbed/cable.py run --emulator 5580 --adb 5041 &   # any port where no adb server runs
tools/testbed/cable.py in
echo out > ~/.cache/orither-testbed/usb-cable/wanted      # `out` itself would ask an adb on that port
```

In the machine, started hidden:

```powershell
powershell -ExecutionPolicy Bypass -File vmcable.ps1 -Usb C:\Users\Public\usb
```

After a pull, ask the machine's adb (`& "$env:LOCALAPPDATA\Orither\adb\adb.exe" devices`, only
while Orither's server runs: one started by hand searches the network, and Windows asks about
that). Wireless debugging needs nothing more, since the link carries it.

The cable rides the machine's network card, so cutting that (`set_link e1000e.0 off` on
QEMU's monitor) cuts the cable with it; it is no test of a cable without a network. An
Orither started again through `vm.sh run` needs `ORITHER_TEST_USB` and `ORITHER_PHONE_APK`
set in the same script, or it sees no cable. The one that starts with Windows has neither.

### An installer built here

Installing, updating, uninstalling and toast notifications need Orither as its installer
puts it (the Start-menu shortcut carries the app id Windows shows toasts under). The
installer is built on Linux, as `release.yml` builds it, with the helper and adb in it:

```bash
tools/testbed/windows/installer.sh
```

`ORITHER_FEATURES=test-usb` gives Orither in it a stand-in for the phones Windows sees on
USB: the folder that `ORITHER_TEST_USB` names, laid out as `tools/testbed/usb_phone.py`
writes it for Linux, with `;` in the names where Linux has `:`. No release has that feature.

It is unsigned, its version is the next patch with `-test.1` (which no release has, and
which the updater offers to nobody), and it ends with the path of the `.exe`. Put that in
the `files` folder below, fetch it in the machine and run it. To have an earlier release to
update from, unpack its source (`git archive v0.6.5 | tar -x -C <folder>`) and run the
script's commands there with that version.

The script downloads nothing. Once, it needs, beside wine, 7z and cargo-xwin:

- the adb files: `node scripts/fetch-adb.mjs windows`
- NSIS 3.11 (tauri 2.12 asks for 3.13 on Windows; 3.11 builds the same script), from
  `https://github.com/tauri-apps/binary-releases/releases/download/nsis-3.11/nsis-3.11.zip`,
  SHA-1 `ef7ff767e5cbd9edd22add3a32c9b8f4500bb10d`, unpacked into
  `~/.cache/orither-testbed/nsis/` (`ORITHER_NSIS` names another folder)
- tauri's NSIS plugin `nsis_tauri_utils.dll` 0.5.3, SHA-1
  `75197fee3c6a814fe035788d1c34ead39349b860`, which a Tauri build on Linux leaves in
  `~/.cache/tauri/NSIS/Plugins/x86-unicode/additional/`: copy it to
  `~/.cache/orither-testbed/nsis/`

wine runs NSIS with a home and a prefix of its own under `target/`, never yours.

The machine uses Windows' 90-day evaluation licence and has no GPU (Microsoft Basic Display
Adapter, 1920x1080, `ORITHER_VM_SIZE` to change it), which makes it a good test of Orither's
software rendering paths too.

### Without a phone

`crates/orither-link/examples/stand_in.rs` is a phone that is not there: it links with the
computer, has calls go on, hears and says steady tones, looks at the screens and moves
fingers over the trackpad, and keeps what it got as files. Its head lists its steps.

```bash
cargo xwin build --release --target x86_64-pc-windows-msvc -p orither-link --example stand_in
```

- **Sound**: the machine's sound card can write what it plays to a file, with
  `-audiodev wav,id=snd,path=<file>` in place of the `none` in `vm.sh`. Its microphone hears
  only silence. Naming the card's two ends "CABLE Input" and "CABLE Output" in Windows' sound
  settings makes a stand-in for a virtual cable: Orither then plays the phone's microphone
  into the card, though nothing comes out of the other end as it would from a real cable.
- **Screens**: `crates/orither-monitor/examples/windows_screens.rs` captures and encodes
  without a link, and prints the pictures of each second, the key frames and their sizes.
  `ORITHER_TEST_VIDEO_KBPS=2000` makes the link narrow. Have something move, such as a page
  that scrolls by itself, or there is nothing to encode.
- The first start of the stand-in and of a build that was not installed each bring up a
  question from Windows' firewall, which covers what is under it in screenshots. Its
  rules name the program's file and any port, so another folder brings the question up again and
  another port does not.

**Two phones** are two stand-ins on Linux: `tools/testbed/two_phones.py <orither binary> <stand_in>`
links both with a test copy, takes the one in focus away and unlinks it, and checks after each step
that what was meant for one phone never reached the other. The binary needs its window built in
(`cargo build -p orither-desktop --features tauri/custom-protocol`, after `pnpm build`).

### What only a real PC and phone can show

Seen in the test machine, on 24 and 25 December 2026, with Orither's own adb: the setup over the
cable, with the phone asking to allow USB debugging and wireless debugging; the cable pulled; the
phone restarted and back over Wireless debugging, with no console window and no firewall question
about adb (its helper ran 14 to 46 seconds after the phone had unlocked, five times on a busy
machine, of which 3 to 6 seconds came after the link); Quit and start again; an update by the installer while adb's server
ran. Windows asked once, at the first start, whether to let Orither through its firewall. A folder
stood for Windows' list of USB devices, and the phone was an emulator without a lock.

Not seen, the shortest to try first:

1. Start Orither for the first time. Does anything flash by? In the test machine a white rectangle
   now and then showed at the screen's top left corner for a moment; since the window is shown only
   once its page has drawn, ten first starts in a row had none. How long does the new window stay
   empty before its words come? In the test machine up to some seconds.
2. Plug the phone in with USB debugging off. Does the setup say it found the phone, and show its
   steps?
3. Turn USB debugging on. Does the phone ask "Allow USB debugging?", and does the setup go on once
   allowed? Note whether Windows needed a driver from the phone's maker or from Google.
4. Unplug, with phone and PC on one Wi-Fi: the window should say "Local network", not "Over the
   internet".
5. With a PIN on the phone: unplugged, restart it and unlock it once. Within a few minutes
   everything should work again.
6. Turn on the phone's camera in Settings, then start Discord, Zoom or Teams anew. Is "Orither
   Camera" among the cameras, and does the phone's picture come? Seen so far: Edge does both.
7. With a graphics card, look at the computer's screens on the phone away from the Wi-Fi, and
   scroll a page. Does the picture keep moving? The test machine only has Windows' own encoder.
8. While a program shows the phone's camera, tap Stop in the notice on the phone, start Orither
   again, and allow the camera again: all as in the test machine, see below?
9. Is the camera's picture the right way up? See [The camera, the right way
   up](#the-camera-the-right-way-up).

The phone's camera was tried with the phone app on an emulator (Android 16) and Orither in the
test machine, linked over the internet, while a program showed the picture. Stop on the phone
ended the picture and turned the switch on the open page off within a few seconds. Both stayed
off after Orither started again, and the phone's camera was not opened in between. The switch in
Settings brought the picture back, and so did "Allow again" on the phone. After the phone app was
killed, its helper started it again and the phone filmed anew 3 and 6 seconds later. After 45
seconds without a network it filmed again 12 seconds after the network was back. Not tried: the
same over the cable or the local network, and on Linux, where the camera needs a v4l2loopback
device. A test desktop sees none on purpose, since the one there may be in use by the Orither of
the person at the computer. The phone's microphone was stopped this way on Linux only.

### The camera, the right way up

The emulator's virtual scene is a room that a turned phone sees turned:

```bash
tools/testbed/android.sh a16 run -camera-back virtualscene
tools/testbed/android.sh a16 console rotate                           # a quarter clockwise
tools/testbed/android.sh a16 console sensor set acceleration 0:0:9.81    # flat on its back
```

`rotate` turns room, sensor and screen; `settings put system accelerometer_rotation 0` locks the
screen first. `sensor set acceleration` says only how the phone is held (45 degrees is
`-6.94:6.94:0`), and the room stays. On 25 December 2026 the picture was the right way up all four
ways, with and without the helper, in Edge in the Windows test machine and in what a Linux computer
would hand to its webcam. That shows that the sum is right for a camera on the back that lies at 90
degrees, and nothing about other phones. So, with a real one, while a program shows the webcam:

1. Hold it upright, then turn it to the left, upside down and to the right. Is the picture the
   right way up each time, within a moment? Upright, all of it should be there, with black at its
   sides; on its side, it should fill the webcam.
2. The same with Android's rotation lock on, and with the phone's screen off.
3. Lay it flat while it films: the picture should stay as it was. Hold it at a slant, near 45
   degrees: it should not turn back and forth.
4. Start the program anew with the phone already lying on its side. Is the first picture right?
5. Try it without the helper too (Android's Developer options off), a tablet, a phone that
   folds, and one whose first camera is another than the main one.

If a phone is always wrong by the same quarter, `adb shell dumpsys media.camera` has its
`android.sensor.orientation` and `android.lens.facing`.

### A capture that nobody takes

What captures on the phone, and what its notice says, at any moment:

```bash
adb shell dumpsys media.camera | sed -n '/Active Camera Clients/,/]/p'
adb shell dumpsys audio | grep -A1 'active? true'
adb shell "ps -A -o PID,ARGS | grep [s]crcpy.Server"
adb shell dumpsys notification --noredact | grep "uses this phone's"
```

`cable.py in` and `cable.py out` replace the link while the phone is linked over the network as
well, 0.2 to 2 seconds later. A capture that is asked for within the half second before that is the
one that used to run on. The test session has no webcam and no sound on purpose, so for the counts
below a build stood in for the program that uses them, by a file that is there or not.

On 25 December 2026, on the Android 16 emulator, a camera, a microphone or both were asked for at a
random moment around the cable going in or out, for 0.05 to 5 seconds, and what still ran 5 seconds
after the computer had let go was counted. "Before" is aabcbd8 on both ends. "Aimed" rounds ask
within the 0.7 seconds before the link is replaced, or just after.

| | rounds | still ran | longest without its name in the notice |
| --- | --- | --- | --- |
| before, with the helper | 30 | 4 | over 100 s, as long as was waited |
| before, with the helper, aimed | 15 | 3 | over 21 s, as long as was waited |
| with the helper | 30 | 0 | none seen |
| with the helper, aimed | 30 | 0 | none seen |
| with the helper, aimed, the phone's screen as well | 20 | 0 | none seen |
| the app itself, aimed | 30 | 0 | 0.5 s, as Android takes its time to show a notice |
| the app itself, aimed, the phone's screen as well | 20 | 0 | 0.5 s |
| the computer as before, with the helper, aimed | 20 | 0 | none seen |

With the computer's Orither frozen (`kill -STOP`, by its number), camera and microphone ended after
6 seconds, both ways, and began again by themselves once it went on; the phone's screen ended after 30,
with the link. With the computer's Orither or the phone's app killed they ended within about a second.
No real phone has been tried.

## A link whose network breaks

`tools/testbed/link-lab.py` runs two real links, a computer's and a phone's, over a small
internet of its own: relays and lookup under their real names, a home router, a mobile
network. All of it is made of network namespaces inside a user namespace, so it needs no
root, touches nothing of this computer's network, and sends no packet out.

```bash
cargo build --release -p orither-link --features lab --example lab
cp target/release/examples/lab /tmp/lab-new
tools/testbed/link-lab.py --binary /tmp/lab-new --repeat 10 gone gone-to-mobile port-stuck deaf
```

A wrong case name lists them all. One run of a lost network says little, since the same
code takes 1 s or 25: compare versions with `--repeat`, which prints every time, sorted.
`LAB_KEEP=1` keeps a run's files, with both devices' logs at the level in `LAB_LOG`.
`--update-pc` and `--update-phone` give one side another binary once the two are linked, as
an update does.

The two are linked as setup does it, over a cable, which here is a Unix socket: it leads past every
network. The cases of single networks (`isolated`, `firewalled`, `vpn` and so on) then pull it out
and time how long the two take to find each other without it. `key-without-cable` has to fail, and
`diagnosis` checks what each side says about one trouble after the other. To compare with a build
that still linked by code, use the script and the commands of its time:
`git show 35b9645:tools/testbed/link-lab.py`.

What a phone spends on a computer that is off shows `computer-off`, in packets for each of
the `LAB_MINUTES`; give it 15 or more, side by side with the version before. The case
`computer-off-restless` adds what mobile networks do all the time: another port on the
outside after every pause, and a relay that gets slow. `LAB_RELAY_LIMIT` makes the relays
slow down each connection that sends more bytes per second, as the public ones do. An older
binary knows neither that nor every record of a newer relay: `LAB_INTERNET` names the one that
runs the relays and the lookup, while `--binary` runs the devices.

The four `back-` cases turn the computer off for `LAB_MINUTES` and time how long it takes to be
back, once for each device being the one that dials, on Wi-Fi and with the phone gone over to
mobile data meanwhile. With 30 minutes the phone has come to its longest pauses.

Two cases put a small library under the phone: in `port-stuck` its port cannot be taken
again after an outage, as on Android's emulator, and in `deaf` it hears nothing any more
until it makes a new endpoint. The lab runs on Linux, so what only Android does, such as
starting processes from an app, needs an emulator.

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

## Without the engine

The app does much by itself (architecture.md, "The screen without the engine"). To test
that, link the phone and leave the engine off, and turn things on one by one:

```bash
adb shell settings put secure enabled_accessibility_services dev.orither/dev.orither.feature.control.ControlService
adb shell settings put secure accessibility_enabled 1
adb shell appops set dev.orither PROJECT_MEDIA allow     # or default, for Android's question
adb shell content call --uri content://dev.orither.cable --method access
```

- `uiautomator dump` turns every accessibility service off while it runs, so touch and
  typing go away for a moment and come back. Do not take that for a fault. Look at the
  phone with `screencap` instead.
- A real test has no adb at all: turn USB debugging off, cut the power (the console's
  `kill`, not `adb reboot`), boot with `-no-snapshot-load` and an adb port where no server
  listens, and drive the phone by its console (`event mouse`, `sms send`, `gsm call`).
  An engine that comes back proves nothing while any adb server lists the phone, so look at
  `adb devices` during and after the run.
- The emulator's modem can lose a call: once in 30 calls answered from a computer, Android
  asked it for its calls while it was still answering, got none, and noted the call as
  missed. `logcat -b radio` shows `GET_CURRENT_CALLS {}` right after `ANSWER`.
- After a crash of the app, Android starts its accessibility service again by itself,
  within about half a minute. Until then `dumpsys accessibility` lists it under "Crashed
  services". `am force-stop` does more: it takes the service out of Android's settings, and
  it has to be turned on again.
- `locksettings set-pin 1357` gives the phone a real lock screen, without which nothing
  stops at the lock.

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
- **What brought the engine back after a restart** shows only while someone looks: read
  `adb devices` on the computer's server once a second from before the restart until the
  engine runs. It may show `127.0.0.1:<port>`, the link's own tunnel, and never the
  emulator. The phone's log agrees: `logcat -b all | grep -E "AdbService|AdbDebuggingManager"`
  has `adb start wireless adb`, then `Received WIFI TLS connected key message`, and the
  engine starts in that second. The counter-test is a network that was never allowed
  (after **Revoke USB debugging authorizations**): there the engine must stay away.
- **Not confirmed:** that a computer's key still starts the engine more than 7 days after
  its last USB use, with Android's limit off. One run with the clock set 9 days ahead said
  so, but nobody watched `adb devices` in it.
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
(cd android && ./gradlew :app:assembleFullDebug -PoritherVersion=0.7.9)
```

```bash
TAURI_CONFIG='{"version":"0.7.9"}' CARGO_TARGET_DIR=target/v079 cargo build -p orither-desktop --features tauri/custom-protocol
```

Start that desktop with `ORITHER_PHONE_APK=<the 0.7.9 APK>`, and with `ANDROID_HOME`
pointing at a folder whose `platform-tools/adb` only exits 1, so that nothing reaches
the phone but the link: **Settings › Phones** then offers **Update to 0.7.9**, and
the phone's helper installs it. With the real adb, the phone on `cable.py` and its helper
stopped, adb installs it over the cable.

### Start without a computer

The phone's own adb (architecture.md, "The phone's own adb") is tried with no computer
at all, but its pages show only once a computer is linked. So link the phone to a
test computer over `cable.py`, without "Stay connected, also after the phone restarts",
then pull the cable and stop that computer. On the phone's Settings page, under
**Start without a computer**, tap **Set up**, turn on Wireless debugging, tap **Pair device with pairing code**, and read the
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
- On an x86_64 emulator the release's arm64 app now and then never got its link up, or lost
  it for good when the network changed: iroh started `ip`, and the forked child hung. It
  shows as a second process of the app's name that never ends (`ps -A`). The app built with
  `-PoritherAbi=x86_64` did not do it in 30 starts, so a fault in the link seen with the
  arm64 app needs a second look with that one before it counts as a phone's. Should a real
  phone ever show it, a netwatch in `vendor/` that starts no process is the way out.
