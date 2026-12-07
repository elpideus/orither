# Needing less debugging: the plan

Most of Orither runs through the engine (architecture.md, "The engine"), which only
adb can start, so it leans on USB or Wireless debugging, and on a computer to bring
adb. Many people who use Orither are not technical, and debugging is where it breaks
for them: another computer restarts it, an "unauthorized" fix revokes it, a banking
app wants Developer options off. This page plans how to need it less, in three tiers,
most help first. Checked against AOSP's Android 16 sources, December 2026; nothing
here is built yet unless it says so.

## Where it stands

- **Done**: the engine is supervised (architecture.md, "When the engine dies"). The
  phone notices a death at once and says why, the computer starts the engine again
  with no limit on tries, Orither keeps USB debugging on and turns off Android's
  7-day limit on computers, after telling the person once, and it only ever undoes
  its own change to Wireless debugging.
- **Prototype**: Tier 2, below, on Android 11 and later (architecture.md, "The phone's
  own adb"). Set up once on the phone, it starts the engine itself after a restart and
  whenever it dies, with no computer. Tried on the Android 16 emulator only.
- **Still true**: only adb starts the engine; the engine dies with adbd, whose cgroup
  the shell may not leave; without Tier 2, a computer has to be connected to start it
  again.

## Tier 2: the phone starts its own engine (Android 11 and later, on Wi-Fi)

The phone pairs once with its own Wireless debugging and runs its own adb client. After
that, it starts the engine itself after every restart, and again the moment it dies,
with no computer and no cable. This is how Shizuku runs.

### One-time setup, on the phone alone

1. Developer options: the person taps Build number 7 times, led by Orither. Orither then
   opens Developer options with `:settings:fragment_args_key=toggle_adb_wireless`, which
   highlights the Wireless debugging row (Shizuku does this).
2. The person turns on Wireless debugging, ticks "Always allow on this network", and
   taps "Pair device with pairing code".
3. They type the 6 digits into a notification of Orither's with a reply field. Settings
   drops its pairing dialog once it goes to the background, so a field in Orither's own
   screen cannot work; split screen is the other way.
4. Orither pairs with `127.0.0.1` at the port announced as `_adb-tls-pairing._tcp`
   (SPAKE2 over TLS), keeps the key pair it made in its own files, connects at
   `_adb-tls-connect._tcp` (the NSD search `Helper.kt` already does), and once runs:
   `pm grant dev.orither android.permission.WRITE_SECURE_SETTINGS`, `appops set
   dev.orither PROJECT_MEDIA allow`, its own accessibility service on (for Tier 1),
   then the engine's launch command.

### After every restart

As Shizuku 13.6 does: on `BOOT_COMPLETED` (and `LOCKED_BOOT_COMPLETED` where it
arrives), the app sets `adb_wifi_enabled=1` (it holds `WRITE_SECURE_SETTINGS` from
setup), finds the port over NSD, connects with its own key, starts the engine, and
turns Wireless debugging back off. USB debugging stays on, which `Helper.kt` already
keeps, so adbd keeps running and the engine with it. `Watch.kt` gains a third
reaction to a death: start the engine itself, the same way, before asking any
computer. The computer's tunnel (architecture.md, "After a phone restart") stays as
the way for phones without Tier 2.

### Building it

What the prototype chose, where it differs from the plan below: **Kadb**, for it is on
Maven Central (only its SPAKE2 comes from JitPack, and Gradle takes nothing else from
there), pairs in pure Java with no native code, uses Android's own TLS rather than a
second Conscrypt, and its TLS connect works (tried on Android 16). Its cost is Bouncy
Castle, about 8 MB more app, and a hidden-API bypass to reach the platform's TLS
exporter for pairing. No boot receiver change was needed: the receiver starts the app,
whose watch finds no engine and starts one. The accessibility service is not turned on,
since Tier 1 does not exist yet.

- **Library.** [libadb-android](https://github.com/MuntashirAkon/libadb-android),
  licensed "GPL-3.0-or-later OR Apache-2.0", fits Orither's GPL-3.0; it pairs and
  connects over TLS, and its SPAKE2 code is LGPL-3.0. [Kadb](https://github.com/flyfishxu/Kadb)
  (Apache-2.0) pairs too; its TLS connect is unverified. Do not take code from LADB:
  its licence adds a clause about store uploads that GPLv3 does not allow.
- **Where.** A new `feature/helper/OwnAdb.kt` (pair, connect, run one command), a
  pairing notification with a reply action, the boot receiver extended (it already
  starts the link), and a "Start by itself" row on the Home screen that leads the
  setup. The engine's launch command and `Protocol.VERSION` stay as they are.
- **Keys.** The phone's adb key is an RSA key pair kept in the app's private files.
  It is a full adb login to that phone, so it never leaves the phone.
- **Checks on a device before shipping**: pairing with the notification reply on
  HyperOS and One UI; the boot flow with HyperOS's Autostart off and on; a phone that
  joins Wi-Fi only after boot (wait for the network, then try); "USB debugging
  (Security settings)" on Xiaomi, which may still gate injected input over loopback.

### Limits

- Wi-Fi is required at every restart: Android 11 to 16 give Wireless debugging only on
  Wi-Fi with a BSSID, so no hotspot, Ethernet or USB tethering. Android 17's ADB Wi-Fi
  2.0 still needs Wi-Fi.
- Android asks once per network ("Always allow on this network"). On a new network the
  phone cannot start its engine until the person answers; Orither should say so in a
  notification.
- Developer options must stay on.
- **Biggest risk**: a Google adb maintainer has floated letting adbd listen only on
  `wlan0` ([issue 526109803](https://issuetracker.google.com/issues/526109803)). That
  would end this tier, Shizuku, and Orither's tunnel through the link alike.

### Shizuku, as an optional provider

People who already run [Shizuku](https://github.com/RikkaApps/Shizuku) should not need
a second setup. With [Shizuku-API](https://github.com/RikkaApps/Shizuku-API) (MIT),
Orither asks for Shizuku's permission (Shizuku shows its own dialog) and uses
`bindUserService` to run the engine's class as the shell user. Two things to know:
that engine dies whenever Shizuku restarts, and Shizuku's own server, started over
adb, sits in adbd's cgroup like Orither's engine, so it dies with adbd too. The
supervisor treats Shizuku as one more way to start the engine, tried before asking a
computer.

## Tier 1: no debugging at all (Android 10 and later)

The app's own ways become the default, and the engine an extra that unlocks the rest.
Each costs a prompt or a switch, which Tier 2's one-time grants can remove.

| Feature | Without the engine | What the person sees | What is lost |
| --- | --- | --- | --- |
| Screen and phone sound | `MediaProjection` in a `mediaProjection` foreground service. One projection and one virtual display for the whole computer session, swapping surfaces as RustDesk does. Sound through `AudioPlaybackCapture` (10+) | A system dialog each session (on 14+ one consent allows one `createVirtualDisplay`), "one app or entire screen" (14+), a status bar chip (15 QPR1+) | Capture stops at screen lock (15 QPR1+), so the dialog comes back after each unlock; secure windows are black. With `PROJECT_MEDIA` granted once over adb: no dialog, no stop at lock |
| Touch and buttons | An `AccessibilityService`: `dispatchGesture` (up to 20 strokes; drags by `continueStroke`), global actions for Back, Home, Recents, the shade, lock | One Accessibility switch; for an APK opened from a download, first App info › ⋮ › "Allow restricted settings" | Hover and the wheel; a little latency; nothing on displays apps made; Android 17's Advanced Protection turns it off |
| Typing | The accessibility input method's `commitText` and `sendKeyEvent` (13+); before 13, `ACTION_SET_TEXT` or the clipboard and `ACTION_PASTE` | Nothing more | Shortcuts in apps that read raw keys |
| Starting screens from the background (apps, calls, notification clicks) | A `CompanionDeviceManager` association, which exempts the app from the background start block and lets it start foreground services from the background | Android's companion chooser, once. The WATCH profile needs only normal permissions, but its dialog calls the computer a watch; COMPUTER and the streaming profiles are for system apps | Not the microphone and camera start rules |
| Microphone, camera | `AudioRecord` and Camera2 in `microphone` and `camera` foreground services, started while Orither is visible or from a notification tap | Once per restart: open the app or tap a notification; the privacy dot | They cannot start at boot (microphone from 14, camera from 15); a call or the app in front can take them |
| Clipboard, phone to computer | A Quick Settings tile or notification button opening an invisible activity, as KDE Connect does; a share target; an optional Orither keyboard | A tap per copy, or another keyboard | Automatic sync |
| Call sound | Bluetooth hands-free, already built | Pairing once | Nothing if hands-free works |
| Texts | New texts and replies through the SMS app's notifications; history through Google Messages for Web | — | History, sent texts, MMS; one-time codes are hidden on 15+ |

Engine only, in every tier below Tier 2: Integrated Mode and Send to computer (an app's
own virtual displays are untrusted, and another app's activity starts there only with
system permissions), full text history, automatic clipboard sync. Never add
`READ_SMS` or `RECEIVE_SMS`: Play Protect blocks any app from outside Google Play that
asks for them.

### Foreground service types

Android 14 requires each foreground service to declare a type and hold its permission.
Orither's `LinkService` is `connectedDevice`. Tier 1 adds `mediaProjection` (started
only after the consent), `microphone` and `camera` (started while visible or from a
notification), each in a service of its own, stopped when its capture ends. An app in
the background may start a foreground service only in a few cases; a companion
association is one of them, but services that use the microphone or camera still need
Orither on the screen or a notification tap to start. Any manifest change goes through
`tools/testbed/android.sh scan` (docs/testing.md).

### Order of work

1. **Background starts first**: a companion association, offered in setup, so that
   `apps/open`, `calls/place` and notification clicks work without the engine. These
   fail with a reason today (architecture.md, "When the engine dies").
2. **Accessibility input**, behind the engine: the computer's input goes to scrcpy
   while the engine runs, to the accessibility service otherwise.
3. **MediaProjection mirroring**, behind the engine, with the projection kept for the
   whole session. The viewer side does not change: the phone still sends H.264.
4. **Typed services for the microphone and camera.**
5. **The clipboard tile and the optional keyboard.**

Each step keeps the engine path where it runs, so nothing gets worse for phones set up
over USB today, and each step's prompt is asked only when the person first uses it.

## Tier 3: a computer once

For Android 10 phones and people who will not open Developer options on the phone.
The one USB session that sets the phone up should also leave grants that outlast the
engine: `PROJECT_MEDIA` (screen without a dialog), `WRITE_SECURE_SETTINGS` (already
granted), the accessibility service turned on with it, and the 7-day limit off (done).
Then mirroring and control keep working through Tier 1 whenever the engine is gone.

## Not known yet

- Whether Xiaomi's "USB debugging (Security settings)" gates input injected over
  loopback from the phone's own adb, as it does over USB.
- Whether HyperOS delivers `BOOT_COMPLETED` to Orither with Autostart off.
- How the companion chooser reads with the WATCH profile, and whether people accept it.
- Whether a `UiAutomation`-based way (an instrumentation borrowing the shell's
  permissions) could run parts of the engine inside the app's own process, out of
  adbd's cgroup. It needs `am instrument` from adb each time, so it would not remove
  debugging; worth a look only if adbd restarts stay common.
