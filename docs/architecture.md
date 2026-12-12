# How Orither works

```
 Desktop                                         Phone
┌───────────────────────────┐                   ┌───────────────────────────┐
│ UI (React)                │                   │ UI (Compose)              │
│   features/<id>/          │                   │                           │
│        │ call, useNotice  │                   │   feature/<id>/           │
│ Tauri  ▼                  │                   │   (Kotlin Feature)        │
│   features/<id>.rs        │   orither-link    │        │                  │
│   (optional Rust Feature) │◄─────────────────►│        ▼                  │
│        │                  │  QUIC, encrypted  │   Engine (shell user)     │
│        ▼                  │                   │   scrcpy server           │
│ Viewer window (own        │                   │                           │
│ process, wgpu + OpenH264) │                   │                           │
└───────────────────────────┘                   └───────────────────────────┘
```

Three rules hold it together:

- The link knows nothing about features. It carries calls, notices and streams
  addressed by a feature name and a method.
- A feature lives in one folder per side, and is registered on one line.
- Anything the UI calls goes to the phone, unless a Rust feature on the computer
  answers it first.

## The link

`crates/orither-link` is built on [iroh](https://www.iroh.computer): QUIC between
Ed25519 identities, with hole punching, relays and address lookup. Each device
keeps one secret key, and a device's id is its public key. A connection is only
accepted from a paired id.

It offers three operations, all addressed by `feature` and `method`:

| Operation | Use |
| --- | --- |
| `Session::call` | Ask something and await the answer. |
| `Session::notify` | Say something, with no answer. |
| `Session::open` | Open a raw byte stream, for files, video or audio. |

Calls and notices are JSON frames: a 32-bit big-endian length, then JSON, at most
16 MiB. A frame too large to send never ends the link: an answer goes as an error in
its place, a call fails on the caller's side, and a notice is dropped. Up to 0.4.0 one
such frame, such as a folder of a hundred thousand files listed, stopped everything
that side wrote while the link still showed as connected. A call waits at most 150
seconds for its answer, longer than the slowest, which wait on the person. A stream starts with a `StreamHeader`, and then belongs to the feature.

### Staying connected

Exactly one session runs between two devices. The device with the smaller id
dials, and retries on a backoff of 1, 2, 5, 10, 30 and 60 seconds. The other side
can only *ring* it, on a separate ALPN, to say it should dial now. A ring pings
any existing session and only replaces it if the ping fails.

Close code 1 means the pairing has ended, and the receiver forgets the peer.

| ALPN | Use |
| --- | --- |
| `orither/link/1` | The session. |
| `orither/ring/1` | Asking the other side to dial. |
| `orither/path/1` | A short connection that gives an existing session a new path. |
| `orither/pair/1` | Pairing, on throwaway endpoints. |

### Routes

Every path is classified as `Route::{Cable, Local, Nearby, Internet, Relay}`, and this
is the order they are preferred in (`RoutePriority`). A path only replaces the
current one on the same route if it is at least 5 ms quicker, which stops flapping.

There is one exception. A direct internet path under 30 ms ranks above Bluetooth,
because a path that quick is running through the local router or close to it, and
Bluetooth could not keep up with it.

Only the QUIC client opens paths, and a new connection opens paths to every known
address. That is what `orither/path/1` is for. When Bluetooth arrives under a
running session, the dialing side holds a short connection open so iroh adds the
Bluetooth path, and the session's selected path then moves over by itself.

That last step has a limit, found while adding the cable (iroh 1.4,
`remote_state.rs`): once a remote has a selected path, a new connection sends only
on that path, and an address learnt later is recorded but never opened on the
connections already running. So a path connection moves a session onto Bluetooth
only while nothing else is selected; the cable does not rely on it (below).

### USB cable

A phone plugged in with USB debugging on is the best route there is: about a
millisecond across, steady, and far more than Wi-Fi carries. The phone listens on
`127.0.0.1:47184` (`Node::serve_cables`, next to the engine's 47183), and the computer
reaches it through adb's forwarding (`features/cable.rs`: `adb forward tcp:0
tcp:47184`, then a TCP connection to the port adb gives). The stream carries QUIC
packets the way Bluetooth's does, under addresses of their own (`nearby::Kind::Cable`).
Anything on the phone can connect to that port too and gains nothing: the link on top
proves who is at the other end, and a stranger's stream is dropped as unpaired.

The cable runs on an endpoint of its own, with the same key and nothing else on it:
no network, no relay, and nothing published (`presets::Minimal`). Because iroh never
moves a running connection onto an address it learns later, the dialing side opens a
fresh session over the cable endpoint, which replaces the one over the network
(`keep_using_cable`). When the cable ends, both sides close the cable's session at
once rather than waiting the 30 s idle timeout, and the network's comes back within a
second. Swapping sessions cuts the streams that were running, once at each plug and
unplug, so the screens viewer and the second screen start their video again by
themselves.

The computer looks for phones every 3 s, and only while a linked phone has no cable:
on Linux only while the system shows a USB device with an adb interface, so it never
starts adb's server for nothing. Phones adb reaches over the network are left out. A
phone whose app does not answer (an older version) is tried again 10 s later.
`ORITHER_TEST_CABLE=1` skips the USB check, for the emulator.

On the cable the screen starts at 16 Mbit/s and 2560 pixels, the camera at 8 Mbit/s,
and the Wireless Monitor and the computer's screens at up to 40 Mbit/s.

### Bluetooth

iroh sees Bluetooth as a custom transport (`nearby.rs`). Any byte stream can carry
it: QUIC packets are written as a 16-bit big-endian length and a payload, after
each side has introduced itself with its 32-byte id. `Node::add_nearby` takes a
stream and adds it as a path. QUIC still does all the encryption.

The computer always dials the phone, and no Bluetooth pairing dialog appears:

1. The phone listens on an insecure RFCOMM socket with service UUID
   `6f726974-6865-7200-8000-00805f9b34fb`. Having the phone dial instead does not
   work, because BlueZ leaves the computer non-connectable by default.
2. Android hides its own Bluetooth address from apps, so the engine reads it from
   `settings get secure bluetooth_address`. The app caches it and sends it to the
   computer as the notice `nearby.address`.
3. The computer finds the RFCOMM channel with a raw SDP request over L2CAP PSM 1,
   and connects. It needs no D-Bus calls to BlueZ for this.
4. It rechecks every 120 seconds, and right after a disconnect. It skips this while
   a local route exists or a link is already up.

Measured between a POCO F7 and a Linux computer: the link is up in about 3 seconds,
with a 55 ms round trip, and carries **64 KiB/s (about 0.5 Mbit/s)**. `screen.rs`
lowers the video to 350 kbit/s at 960 pixels on this route, and the camera to
350 kbit/s. On the other routes the screen starts at 8 Mbit/s (local), 6 Mbit/s
(internet) or 4 Mbit/s (relay), and the camera at 4 or 2.5 Mbit/s.

`bluer` 0.17 returns from `connect` before the connection is up. `nearby/linux.rs`
works around that in `settled`, by waiting for the socket to turn writable.

### Pairing

The computer shows a token: an 8-character code such as `K7QM-2XPD`, or a 26-character
QR URI, `orither://pair/...`. Argon2id stretches the token into 32 bytes for a
throwaway endpoint secret and 32 bytes for a MAC key, so the joiner derives where to
connect from the token alone. The two sides then exchange their real ids and prove
they hold the token with a keyed BLAKE3 hash.

The host saves the peer before it replies, and the joiner saves before it hangs up,
so neither side can end up paired alone. An invite lasts 5 minutes, and allows 5
attempts.

On the phone, a pairing link (`orither://pair/…`, which the QR code holds) is only
followed once the person taps **Link** on a question that says what a linked computer
can reach. Any web page or app can open such a link, and up to 0.4.0 the phone joined
at once, so one tap on a crafted link linked the phone to a stranger's computer. A code
typed or scanned in Orither's own screen needs no question. A link is followed once:
not again when the screen turns, nor when the app is opened from Recents.

Since any phone linked before then might have been linked that way, the computer's
first start of 0.5.0 unlinks every phone once (`link.rs` `unlink_once`, marked done in
`unlinked-after-pairing-fix`, and retried at the next start if a phone could not be
unlinked). A phone forgets the computer when it next reaches it, since the computer
refuses it, whether it dials or rings. The window opens on the pairing screen, which
names the phones and says why until one is linked again, and a desktop notification
says the same for someone away from the window. The release notes say it first, so
that 0.4.0's Updates settings show it before it installs.

The joiner dials from its own endpoint, which is up already. Up to 0.3.0 it bound a
throwaway endpoint for that too, and on a phone a second `bind` sometimes never
returned: a pairing link that started the app, as USB setup's does, then failed
after 45 seconds two times in three on the test emulator. Each dial gets 10 seconds
before the joiner tries again, since the host publishes its address moments after
showing the code.

## The engine

An Android app cannot capture the screen silently, inject input, or watch the
clipboard from the background. The shell user can, and the only way in is adb. So
Orither runs a small program from its own APK as the shell user:

```
CLASSPATH=<apk> app_process / dev.orither.engine.Main <secret>
```

The computer starts it with `adb shell` (`helper::ensure_engine`) whenever a phone
connects. It finds the phone on USB by its model and then by its install, since phones
of one model look alike to adb: the launch command names the APK's path, which Android
picks at random for each install, and `pm path dev.orither` must list it, or the
command, which first stops any engine, could reach another phone. USB setup checks the
same way that a phone already linked is the one on the cable before it takes it for
that phone (`setup.rs` `linked`). It then keeps running without the cable, until adbd stops: see "When the
engine dies" below. The app reaches it on loopback port 47183, and both sides prove they hold the secret
with HMAC-SHA256. Any app on the phone can connect to that port, or sit on it first,
so a connection has 5 seconds to prove itself, at most 8 may be proving themselves at
once, and an accept that fails costs that connection, not the engine. The app's side
gives each step a time limit too, so a port that never answers fails instead of
hanging. The engine writes what stops it to `/data/local/tmp/orither/engine.log`.

**An engine survives app reinstalls.** Bump `Protocol.VERSION` whenever engine code
changes, or the old engine keeps running.

The engine runs the scrcpy server for video, control and microphone audio, and
offers `grant`, `activity`, `bluetooth`, `clipboard` and a few more operations.
It reads scrcpy's output to learn the id of each display a capture makes.

### When the engine dies

**The engine dies whenever adbd stops**, with the phone still on. init gives each
service a cgroup of its own and kills the whole group when the service stops, and
everything started from `adb shell` is in adbd's (`/system/uid_0/pid_<adbd>`): `setsid
nohup` changes the session, not the cgroup. Leaving it is not allowed: on the Android 16
emulator `/sys/fs/cgroup` and every group under it belong to `system:system`, mode 0775,
and the shell gets "Permission denied" writing `cgroup.procs`. adbd stops when another
computer runs `adb tcpip` or `adb usb` (scrcpy's `--tcpip` too), when USB debugging or
Developer options are turned off, when "Revoke USB debugging authorizations" is used,
and, on some phones, when the USB mode changes. This is how "I plugged my phone into
another computer and Orither stopped working" happens.

So the app watches the engine (`feature/helper/Watch.kt`). It holds one connection open
with the engine's `watch` operation, which the engine never answers again; the phone
closes it the moment the engine's process goes, so noticing costs nothing while it
waits. Two seconds later, unless a computer has already started a new engine in its
place, the app says why, as far as an app can tell. A phone set up with **Start by
itself** then starts the engine again itself ("The phone's own adb", below), and the
computers need not hear of it. Otherwise the app sends `helper/lost` to every
connected computer. The computer starts the engine again at once, and keeps trying
for as long as the phone stays connected (`helper.rs` `supervise`): after a failure
worth waiting out, such as no Wi-Fi yet, it waits 10 seconds, then twice as long each
time up to 10 minutes. After one that needs the person, it only looks for the phone on
USB, every 20 seconds, which costs the phone nothing, until the phone says something
changed (`helper/retry`). It also asks for the status every 5 minutes, in case the
phone could not say, and every 30 seconds for a phone too old to say.

**Why it stopped.** As it starts, the engine records how debugging stands
(`engine/Debugging.kt`, the `debugging` operation and `watch`'s answer): adbd's pid and
start time, its own cgroup, `service.adb.tcp.port`, `persist.adb.tls_server.enable`,
`sys.usb.config`, `adb_enabled`, `adb_wifi_enabled`, `development_settings_enabled`,
`adb_allowed_connection_time`, and the computers' keys that `dumpsys adb` lists, by a
short SHA-256 fingerprint of each key's base64 text. An app may read the switches but
not adbd, so the first answer (`Why.at`) comes from those: Developer options or USB
debugging gone from on to off, read both as the engine dies and two seconds later,
since Android may undo the change within a second (the emulator, which has no USB
hardware, turns USB debugging straight back on). Otherwise it is most likely an adbd
restart. Once a new engine runs, its record makes the answer sure (`Why.after`): the
same adbd means the engine stopped by itself; a new `service.adb.tcp.port` means a
computer ran `adb tcpip`, a cleared one `adb usb`, a new `sys.usb.config` a USB mode
change. `helper/status` carries the answer (`stopped`) for a day, so a computer that
was away when it happened still learns it once. The phone's own screen shows it too.

| What happened | The phone says | The computer then |
| --- | --- | --- |
| Developer options off | `developer-options` | does not undo it, and says to turn them on again with USB debugging; starts the engine once they are |
| USB debugging off | `usb-debugging` | starts the engine over Wi-Fi, turning USB debugging back on, and says so |
| `adb tcpip` / `adb usb` elsewhere | `tcpip` / `usb` | starts the engine again, by cable or over Wi-Fi |
| USB mode changed | `usb-mode` | the same |
| Authorizations revoked | `restarted` | finds its key refused over Wi-Fi and says "plug it into this computer once" |
| The engine stopped itself | `stopped` | starts it again |

**A refused key.** adbd's TLS refuses a key it no longer keeps, and adb 37 then prints
only `failed to connect to <address>`, with no reason after it (a real connection
failure names one, and the address is the computer's own listener, which always
answers). The computer takes two of those in a row for a refusal and says why from the
death the phone reported: its key missing from the kept keys means it was allowed
without "Always allow", which lasts only until adbd restarts; with no 7-day limit on
the phone, or the cable used within it, the authorizations were revoked; otherwise the
key expired. Each answer ends with "plug it into this computer once", or, when the
phone already waits on USB, "allow USB debugging on your phone".

**Features say so.** Without the engine, `apps/open` and `calls/place` used to start
the activity from the background, which Android drops with no error, and report
success. They now do that only while Orither is on the phone's screen, and otherwise
fail with why. Texts and copying from the phone stop until the engine runs again, and
the computer's notice of the death says so.

How to need debugging less, or not at all, is planned in
[without-debugging.md](without-debugging.md).

**It reads the texts, too** (`Texts.kt`): the app asks for no SMS access, since Play
Protect blocks any app from outside Google Play that asks for `READ_SMS` or
`RECEIVE_SMS`. The engine runs Android's `content query` command, as the shell, for
`threads`, `texts`, `newest-text` and `texts-since`: a content resolver in the engine
names the system's package as the caller, which Android refuses from the shell's
uid, and Android sends the engine no change reports either, as it is no app process
Android knows. So the app asks for new texts when the default SMS app posts a
notification, and every 30 seconds while a computer is connected, and adds contact
names with its own contacts permission.

**adb comes with Orither** (`adb.rs`): the installers carry Android's platform-tools
adb (`scripts/fetch-adb.mjs`, `adb.<os>.conf.json`). An adb the person installed
comes first, since two adb versions stop each other's server. On Windows it runs
without a console window. Orither's own adb runs with `ADB_MDNS=0`: it finds phones
by cable, and its search of the local network listened on every network, so Windows
asked to let "adb, publisher unknown" through the firewall. adb leaves its server
running after Orither closes, holding `adb.exe` and its DLLs open, so the Windows
installer stops the adb in Orither's folder before it copies or removes files
(`src-tauri/windows/hooks.nsh`); before, an update stopped at "Error opening file for
writing: …\adb\AdbWinApi.dll". On Linux that server also kept Orither's AppImage
alive: the AppImage's runtime unmounts the image and exits once every holder of a
pipe it hands its program is gone, and adb's server inherited that pipe and started
in a folder inside the mount. So Orither marks what it was started with close-on-exec
as it starts (`keep_inherited_files`), and runs adb from `/`.

### Setting a phone up over USB

`features/setup.rs` does the whole setup with one cable. The pairing screen lists
what `adb devices` sees (`setup/devices`), and so does Settings, under **Turn
everything on over USB**, for a phone linked with a code that never had the cable;
**Set up** (`setup/start`) then:

1. installs the Android app of the computer's version with `adb install -r -g`
   (downloaded from the release and checked against its `SHA256SUMS`), unless the
   phone has it. Play Protect checks USB installs too, so the step waits for the
   person to confirm on the phone, and explains adb's failure codes. Xiaomi, Redmi
   and POCO phones refuse `-g` without **USB debugging (Security settings)**, which
   also keeps the computer from touching their screen, so the app is installed
   without it and the result says how to turn that setting on;
2. links the phone by opening the pairing link the screen shows on it
   (`am start -d orither://pair/…`), unless it is linked already. The phone asks
   before it follows a pairing link, from here or from anywhere else, since any web
   page or app can send one, and a linked computer can reach everything; the person
   taps **Link**, and the computer waits two minutes for that;
3. starts the engine (`helper::ensure_engine`);
4. asks the app to turn everything on (`helper/allow`), which reports what Android
   kept off.

Nothing is installed from a file on the phone, so Android's restricted settings
don't apply. For an app that was, its grants first set the `ACCESS_RESTRICTED_SETTINGS`
app-op, as Android's own "Allow restricted settings" does.

Only one adb server can hold a phone, and every server claims the USB phones it can:
one left running by Android Studio, scrcpy or a test hides the phone from Orither's
adb, and setup used to show nothing at all. On Linux, `setup/devices` also reports
`held`: the phones on USB with an adb interface (class ff, subclass 42, protocol 01
in `/sys/bus/usb/devices`) whose USB path Orither's adb does not list, and, while
there are any, `others`: every other adb server, read from `/proc` (its port from
`-P` or `-L tcp:…`, the program that started it, a script by its own name, and how
long it has run). The UI says which phone is held, after two looks in a row so a
phone just plugged in does not flash it, with **Stop** for each server of the
person's own (`setup/stop-adb {pid}`, checked again just before, then SIGTERM, then
SIGKILL after two seconds) or **Restart adb** when no other server is found
(`setup/restart-adb`), since a server that started while another held the phone may
not take it up when it comes free. Other systems report nothing yet.

### Updating the phone's app

`setup/phone-app {peer}` says which version a linked phone has (`system/about` →
`app.version`, from this version on; older apps say nothing and count as behind), and
`setup/update {peer}` installs the computer's, downloaded as for setup, wherever the
phone is (`Setup::update`):

1. An app that says `app.installs` gets the APK over the link, on the stream
   `update/install {size}`. It checks it (`PackageManager.getPackageArchiveInfo`):
   Orither, signed with the very key of the installed app, and no older, and answers
   `{"checked": true}`. Then it hands it to the engine (`install {size}` and the
   bytes), which writes it to `/data/local/tmp/orither/update.apk` and runs `pm
   install -r`, as `adb install` does. Android checks the key again and refuses an
   older version by itself. Installing ends the app, and with it the stream; a
   failure comes back as a second line. The engine then starts the new version's
   engine with its own secret, which ends it (`restartFromUpdate`, the app's launch
   command with the new APK), so the update needs nothing from the computer after.
   An engine that is not running, or older than protocol 11, answers `"helper":
   false`, and the computer goes on to adb.
2. Otherwise adb: over USB when this phone is on the cable (`helper::on_usb`, the
   same check of the install as for starting the helper), or through the link with
   wireless debugging opened for the moment when the phone allows **After
   restarts** (`helper::through_wireless`, as below). `dumpsys package` first says
   which version the phone has, since such an app does not. Without a cable the
   install's answer often goes with the app it ended.
3. The update counts once the phone is back with the new version, within four
   minutes; then `helper::ensure_engine` replaces an engine that adb's install left
   running the old code.

The UI shows it in **Settings › Phones**, and hears `setup/updating {peer, step}`
(`download`, `send`, `install`, `restart`), then `setup/updated {peer, version}` or
`setup/update-failed {peer, error}`. A linked computer could already do far more
than install Orither; installing only ever replaces Orither, with Orither.

A few seconds after each phone connects, the computer asks for its version again and tells
the UI (`setup/phone-app {peer, ...}`, as the call answers), so that **Settings › Phones**
is right after an update by any other way. When the phone's app is older, Orither shows a
notification of its own, "Update Orither on <phone>", once for each version of Orither on
the computer (`phone-updates-told` in its settings, by phone), as phones connect again and
again. Its click shows the window on **Settings**, where the phone's **Update** button is:
an own notification whose app is `orither:<page>` (`notifications::opens`) makes the UI open
that page (`nav/open {page}`). It goes once the phone is updated.

### After a phone restart

The link comes back by itself after a restart, but the engine does not, and only
adb can start it. So once the app holds `WRITE_SECURE_SETTINGS`, which the engine
grants for **After restarts**, the computer brings its own adb through the link
(`features/helper.rs` and `feature/helper/Helper.kt`):

1. The computer calls `helper/open`. With Developer options off the phone refuses
   (`developer`): that is the person's way to keep debugging off. Otherwise it turns
   USB debugging on if it is off, since adbd started only for Wireless debugging stops
   again when Orither turns that off, taking the new engine with it. Then it sets
   `adb_wifi_enabled` to 1, noting, if it was off, that this is Orither's doing. On a
   network the user has not trusted, Android turns it straight back off and asks
   them. The phone tells the computer (`asking`) and waits a minute.
2. The phone finds adbd's TLS port through NSD (`_adb-tls-connect._tcp`), keeps the
   announcements from its own addresses that answer on loopback, and replies
   `{state: "ready", port}`.
3. The computer listens on `127.0.0.1:<any>` and carries each connection there over
   a `helper/connect {port}` stream, which the phone joins to `127.0.0.1:<port>`.
4. The computer runs `adb connect` to that address, then the launch command, then
   `adb disconnect`, and sends `helper/close`. The phone puts the setting back.

This uses the computer's own adb key, which the phone already trusts from USB, so
there is no pairing code and no key to copy. adbd sees a connection from the phone
itself, so this works over every route, the relay included.

Wireless debugging stays on only for those seconds. The phone also turns it back
off after 2 minutes, and when the computer that opened it disconnects; another
computer's `close` does not end it.

**Orither only undoes its own change.** It puts Wireless debugging back off only while
the setting is still as Orither left it: the moment anyone else changes it during an
open, it is theirs. At the app's next start it undoes an open only if that open could
still be under way (begun under 2½ minutes ago); before, it restored a saved value
however old, turning off Wireless debugging the person had since turned on for another
computer. If the person answers Android's question after the phone gave up waiting,
the setting stays as they left it, and the phone tells the computers (`helper/retry`)
so that they start the engine now; before, it turned Wireless debugging off whenever
it came on in the next 5 minutes, including when the person turned it on for another
computer. Android itself turns Wireless debugging off when the phone leaves that
Wi-Fi network.

**Android forgets a computer 7 days after its last USB use** (`adb_allowed_connection_time`).
Connections over Wi-Fi do not count: AOSP stamps a key's last use only for USB, so the
4-day "quiet run" Orither used to do through Wireless debugging kept nothing alive, and
is gone. Instead, once the app may write secure settings, it turns the limit off
(`feature/helper/KeyLimit.kt`), after telling the person once: a notification, "Your
computers stay allowed", or, if they get no notifications from Orither, the same words
on its screen, which stay there with **Keep the 7-day limit**. That puts the limit back
as it was. Orither turns the limit off again after Developer options were turned off
and on, which resets it; if the person puts it back in Developer options themselves,
Orither leaves it. The computer still records when it last reached each phone by cable
(`helper-contact`), to tell an expired key from a revoked one.

A quiet open (`{quiet: true}`) never makes Android ask, so the phone only does it on a
network that was trusted before. Today's computers no longer ask for one. Android
trusts networks by BSSID, which apps cannot read, so the phone tells them apart by a
hash of the gateways, interface, domains and DHCP server.

**Rehearsal.** For Android to ask while the user is holding the phone, rather than
after a restart, the phone sends `helper/ready` when the user allows something on a
new network. The computer then runs the steps without a command.

Android's question can vanish before anyone sees it. At the end of USB setup on a
POCO F7, it appeared just as a tap landed on Orither's screen under it; Android gave
that tap to Orither, moved Orither's task to the front, and the question went behind
it and closed, while the computer said "Check your phone". So the phone waits 3
seconds after the person allowed something before it sends `helper/ready`, and
while Android asks it posts a notice of its own that opens Wireless debugging in
Developer options, where turning it on asks again. The notice goes once the person
allows, or after the late answer stops counting. The computer's "Check your phone"
offers **Ask again** (`helper/rehearse`), and a rehearsal that ends unanswered says
that only restarts are not covered yet, not that the helper failed.

Tried on a POCO F7 with Android 16, far from its computer: a stopped helper came
back in about 6 seconds, with wireless debugging off before and after. On the
Android 16 emulator, with the computer's adb unable to see it: back within 2 to 5
seconds after the engine was killed, after `adb tcpip` and `adb usb`, after USB
debugging was turned off, and after Developer options came back on; Android's question
answered late, after a revoke, led to the refusal and its words. A real restart, and
HyperOS, are not tested yet.

### The phone's own adb

A phone on Android 11 or later can start the engine with no computer at all
(`feature/helper/OwnAdb.kt`), once the person pairs Orither with the phone's own
Wireless debugging. It is the plan's Tier 2 ([without-debugging.md](without-debugging.md)),
built as a prototype. The adb client is [Kadb](https://github.com/flyfishxu/Kadb)
(Apache-2.0), whose SPAKE2 for pairing is pure Java (GPL-3.0); it reaches the phone's
own TLS library through LSPosed's hidden-API bypass, and brings Bouncy Castle, about
8 MB of the app's size.

**Setting it up**, from the Home screen's **Start by itself** row:

1. With Developer options off, the row says how to turn them on and opens About phone.
2. Otherwise a tap posts Orither's pairing notice and opens Developer options with
   Wireless debugging's row highlighted (`:settings:fragment_args_key`). The person turns
   Wireless debugging on, with **Always allow on this network** if Android asks, and
   taps **Pair device with pairing code**.
3. Meanwhile the app listens for `_adb-tls-pairing._tcp` (`AdbServices`, the same NSD
   search the computer's tunnel uses), which adbd announces only while Settings shows a
   code. Then the notice alerts again, with a reply field. Settings closes its dialog
   once it leaves the screen, so the code cannot go into Orither's own screen; the
   notification shade or a heads-up keeps Settings in front.
4. The app pairs with `127.0.0.1` at that port, under the name "Orither", which
   Wireless debugging then lists among its paired devices. Its RSA key is made once and
   kept in the app's files (`files/adb/key.pem`): it is a full adb login to the phone.
5. It connects at `_adb-tls-connect._tcp` and runs `pm grant … WRITE_SECURE_SETTINGS`,
   then, through the open below, `appops set … PROJECT_MEDIA allow` and the engine's
   launch command. The notice says it is done, and that Wireless debugging may be
   turned off again.

**Starting the engine.** The watch tries the phone's own adb when the engine dies, and
when the app finds no engine at all, as after a restart (the boot receiver starts the
app, which starts the watch). It opens Wireless debugging through `Helper.withWireless`,
as a computer's open does: USB debugging on, Wireless debugging on only while it is
needed and only if the setting is still Orither's doing, and quiet, so only on a
network where Orither has seen Android allow it. Then it connects with its key, runs
the launch command, waits for the engine, and puts Wireless debugging back.

| What stops it | What the phone does |
| --- | --- |
| No Wi-Fi yet, adbd slow to announce itself, a computer's open under way | tries again in 15 seconds, then twice as long each time, up to 5 minutes |
| A network Orither has not seen Wireless debugging allowed on | tells the computers, and posts "Tap to start it again on this Wi-Fi network": the tap opens Wireless debugging even so, and Android may ask the person about the network |
| Its key refused (Revoke debugging authorizations, or Forget in Wireless debugging) | forgets that it was paired, says so in a notice and on the Home row, and tells the computers |
| Developer options off | nothing until the person turns debugging back on, which wakes the watch |

**A refused key** shows itself, with TLS 1.3, only on the first read after the
handshake, as the alert `SSLV3_ALERT_CERTIFICATE_UNKNOWN`. Kadb maps refusals to
`AdbPairAuthException` only during the handshake, so `OwnAdb.refused` reads the alert
itself. Before, the phone took the refusal for a passing failure and toggled Wireless
debugging every few minutes for ever.

**Kicks are dropped once an engine is watched.** A kick left from the moment the phone
started an engine cut the next wait short, so a failed try was tried again 3 ms later,
which turned Wireless debugging back on right after Orither had turned it off.

Tried on the Android 16 emulator, with no computer connected and the linked test
computer's adb cut off: pairing from the phone alone (twice, the second time after
Forget), then the engine back in about 4 seconds after it was killed, with Wireless
debugging on and with it off (turned on for 2 seconds, then off again), after USB
debugging was turned off, and about 7 seconds after a restart's `sys.boot_completed`.
On an unfamiliar network the notice's tap started it. Not tried: real phones, HyperOS's
Autostart, Xiaomi's "USB debugging (Security settings)", a network Android asks about
(this emulator's network was trusted before), and Revoke itself (Forget was tried).

## Screen and Integrated Mode

The phone encodes H.264 and the link carries it. A window in a process of its own
(`orither --viewer`) decodes it with OpenH264 and draws it with wgpu. Video goes to
the viewer's stdin, its input comes back on stdout, and closing stdin closes it.
A separate process keeps a decoder crash or GPU trouble out of the main app.

### Keeping video live

A link can carry less than the phone's encoder makes: a busy Wi-Fi, a relay, a
route that changes to Bluetooth. A byte stream does not drop anything, so the
excess used to wait in buffers on the phone (the QUIC stream alone holds about
1.25 MB), and the picture fell further behind for as long as the link stayed slow:
26 seconds within half a minute on a 1.5 Mbit/s link in the test lab.

Video now goes through `orither_link::video` on both sides. The computer asks for
it with `paced: true` when it attaches a capture's video, and a phone that paces
starts the stream with `pace` before scrcpy's codec id. After every read, the
computer sends back how many bytes it has taken in all, as a big-endian u64. The
phone hands the link another piece only while the oldest unconfirmed one has waited
no more than the quickest confirmation of the last 3 seconds plus the larger of
250 ms and that quickest confirmation again (a round trip over Wi-Fi and the
internet swings between one and two times its best), and while everything
unconfirmed fits twice what the link delivered in that time (the best delivery rate
of the last 2 seconds, at least 32 KiB). A picture that waits 400 ms is dropped with
every waiting picture before the newest key frame; every drop costs a key frame,
which on a slow link is a wait of its own. With no key frame waiting, the phone
sends a header with every flag set and no data, and drops pictures until a key frame
comes, repeating that header every second meanwhile. The window answers it with
scrcpy's `RESET_VIDEO` (17), at most once a second,
which restarts the encoder with a key frame but keeps the display and its app. The
camera has no control channel, so it asks the encoder for a key frame every second
(`video_codec_options=i-frame-interval:int=1`) instead.

A phone app that does not pace ignores `paced` and starts with the codec id, and
the computer then confirms nothing, so either side works with an older other.

In the lab (emulator, Settings scrolled hard, a link limited to the rate given):

| Link | Before | Paced |
| --- | --- | --- |
| unlimited | 58 fps, a few ms behind | the same |
| 6 Mbit/s | 36 fps, 7 s behind and growing | 32 fps, at most 0.25 s behind |
| 1.5 Mbit/s | 7 fps, 26 s behind | 7 fps, at most 0.3 s behind |

### Fitting the bit rate to the link

Pacing keeps the picture live, but a link that stays slower than the encoder still
gets bursts of pictures after key frames. Upstream scrcpy cannot change its bit rate
while it runs, and restarting a capture would close an Integrated Mode app's
display. So the Android app carries scrcpy's server with a small change
(`android/scrcpy/bit-rate.patch`, built by `android/scrcpy/build.sh` from the pinned
release): control message 100, followed by a big-endian u32, sets the running
encoder's bit rate (`MediaCodec.PARAMETER_KEY_VIDEO_BITRATE`), and an encoder started
again after a reset or resize keeps it. The server keeps scrcpy's version name,
since an engine that is still running from the app before an update checks it.

A phone app that has it answers `screen.abilities` with `{"bitRate": true}`. The
computer then hands the window the route's bit rate as the top, and the window
(`orither_viewer`'s `rate`) cuts it to 60% each time the phone drops pictures
(before asking for the key frame, so the key frame comes at the new rate), and to
80% when pictures keep coming over 300 ms late for a second, at most once a second,
down to 500 kbit/s. After 5 seconds on time, and 10 after a drop, it raises the bit
rate a fifth at a time, back up to the top.

In the lab, scrolling hard over a link with an uneven 100 ms round trip:

| Link | Paced only | With the bit rate fitted |
| --- | --- | --- |
| 3 Mbit/s | 7–16 fps, 3–4 key frames in 2 s | 56–64 fps after about 6 s, a key frame now and then |
| 1.5 Mbit/s | 1–4 fps | 17–24 fps |
| unlimited | 59 fps | 60 fps, the bit rate never cut |

The emulator's software encoder overshoots low bit rates, which keeps the 1.5 Mbit/s
case from smoothing out further; a phone's hardware encoder keeps to them better.

Integrated Mode starts the app on a virtual display of its own (`new_display`,
`flex_display`), so a resized window resizes the phone's display and the app reflows.
On Linux it also writes `orither-<package>.desktop`, whose `StartupWMClass` matches
the window, which gives it the app's icon and name in the taskbar and launcher. On
Windows it writes a Start-menu shortcut under **Orither apps** with the app's icon
and the app id `orither-<package>`, which the viewer takes too, so each phone app has
a taskbar button of its own (`screen/shortcut.rs`).

A window that follows its size opens before the capture starts. Its first message
is its size, which becomes the display's size from the start, so that an app adapts
to the computer once rather than again a moment later. That size, and anything else
for the control channel, waits for the codec id on the video channel. scrcpy starts
taking control messages before its encoder exists, and a resize in that moment kills
the capture.

**Send to computer** moves an app that already runs. The Quick Settings tile
(`HandoffTile`) only sends `screen.handoff` to the computer, which may first have to
start the engine. A tap sends to the computer used last, which is the last one sent
to or the last to start a capture, if it is connected, or else to the first one that
is. A long press opens the tile's preferences activity (`HandoffPicker`) to choose.
The picker has a task of its own and removes it before it sends, so the app under it
is the one in front again. The computer then asks the phone for the app in front
(`foreground`: the engine collapses the shade and reads the tasks through its
`ShellContext`), opens the app's window, and asks for that task to move onto the
window's display (`move`, which is `am display move-stack`). The app keeps its
process and where it was. Android does recreate its screen for the new size and
density, as it does on rotation, unless the app handles that itself. This display
has `vd_destroy_content=false`, so when the window closes or the link drops, Android
puts the app back on the phone's screen instead of closing it.

In the window, left click is touch, right click is back, and middle click is Home.

Xiaomi, Redmi and POCO phones show their screen to a computer but drop its touches
unless **USB debugging (Security settings)** is on (and the phone restarted), and
nothing in the stream says so. scrcpy logs it ("INJECT_EVENTS permission"), and the
engine remembers that. The computer asks `screen.touch` as a window opens and every
3 seconds while it is open; the answer is that flag, whether the phone is a Xiaomi,
and `persist.security.adbinput`, an undocumented note of the setting that only
counts when it says 0. A refused window says so in its title, and the main window
explains the setting.

## Clipboard

The engine watches the phone's clipboard through a `ShellContext`, and the app writes
it. The phone only reports changes while the computer asks (`follow {on}`). Files go
from the computer into `Download/Orither`, and reach the clipboard as a `FileProvider`
URI. A guard on each side stops a clip from echoing back. The computer looks at its
own clipboard twice a second, but only while sharing is on and a phone is connected;
otherwise it leaves the clipboard alone.

## Hardware

On Linux, `pactl` creates a `module-pipe-sink` and a `module-pipe-source` with FIFOs
in `$XDG_RUNTIME_DIR/orither/`, as s16le 48 kHz stereo. Both set `node.virtual=false`,
because KDE's sound panel hides virtual devices, and a low `priority.session` so they
never become the default on their own. Orither removes them as it quits, on SIGTERM
too, and removes any a crash left behind when it starts.

- **Speaker:** whatever reaches the sink goes to the phone over the stream
  `speaker.play`.
- **Microphone:** the engine's scrcpy audio capture goes into the source, but only
  while a program records from it, which `pactl subscribe` reports. Level meters
  (`stream.monitor`) do not count. The phone keeps listening for 5 seconds after the
  last program stops, and its sound meanwhile is thrown away. PipeWire's pipe source
  still holds the last fraction of a second it had not handed on (it buffers about
  8192 frames) and plays that when the next recording starts, so once the phone stops
  listening the source is unloaded and loaded fresh. A program that starts recording
  within the 5 seconds can still get that fraction. Writes carry whole frames of at
  most 4096 bytes, which a pipe takes whole, so a stop can never leave half a frame in
  the FIFO.
- **Camera:** H.264 from the phone's camera is decoded into a `v4l2loopback` device,
  as YU12. It is paced like the screen (see [Keeping video live](#keeping-video-live)). Loading that module takes root, so **Set up** runs `pkexec` once
  (`hardware/camera_setup.rs`): it writes `/etc/modules-load.d/orither-camera.conf`
  and, unless another file already sets the module's options,
  `/etc/modprobe.d/orither-camera.conf` with `card_label="Orither Camera"
  exclusive_caps=1`, then loads the module if nothing has. From then on it loads at
  every start. With `exclusive_caps=1`, programs only list the device while a writer has
  it open with a picture on it, so Orither keeps it open with black on it. The phone
  films only while a program streams from the device, which v4l2loopback 0.13 and
  later report with its `V4L2_EVENT_PRI_CLIENT_USAGE` event. Older versions cannot,
  and then the phone films all the while. As with the microphone, filming goes on for
  5 seconds after the last program stops. Until the phone's first picture arrives,
  black goes out ten times a second, so a program gets pictures at once. A program
  that starts reading gets the last picture on the device first, so black replaces
  the phone's last picture when filming stops.
- **Camera size:** the device's size can only change while no program holds it. It
  opens at the size the phone's pictures had last time, which is kept in
  `hardware-camera-size.json`, and at 1280×960 before that. A picture of another
  size is centred, cut down or edged with black to fit. Once filming stops, the
  device opens again at the phone's size.

## WhatsApp

The WhatsApp page is WhatsApp Web, WhatsApp's own site, loaded from
`web.whatsapp.com`, unless the person chooses Orither's own client in Settings
(see [Orither's own WhatsApp client](#orithers-own-whatsapp-client) below). For
WhatsApp Web, Orither adds no scripts or user agent of its own, and does only what
a browser does, which keeps the account safe. Linux has it in `whatsapp/web.rs`,
Windows in `whatsapp/web_windows.rs`.

On Windows it is WebView2, hosted directly through `webview2-com` in a child window
over the page's slot, with its own profile. Tauri's own webviews carry Tauri's
scripts, which WhatsApp Web must not get. WebView2 takes no user style sheet, so on
Windows WhatsApp keeps its own colours and only follows light or dark.

- **The view** is a second WebKitGTK view. Tauri cannot place one on Linux, so at
  start the window's own view moves into a `gtk::Overlay`, and WhatsApp Web's lies
  over it. The page keeps an empty slot and sends its place whenever it changes,
  with its corner radius and the colour behind it. GTK clips nothing round, so four
  small corners in that colour round the view off. While anything around the slot
  moves or fades, as when the page opens, the view hides. It fades in once the slot
  is still and WhatsApp Web has loaded.
- **Its look** is Orither's, through a user style sheet like a browser's
  (`whatsapp/look.rs`). WhatsApp Web keeps its colours in CSS variables, mostly its
  design system's `--WDS-…`, each with an `-RGB` twin for see-through shades. The
  sheet sets them from the theme on every element, since WhatsApp sets them at
  several depths, along with the system font, the caret, selection and scrollbars.
  Chat lists and bars take the view colour, the chat itself the window colour, and
  bubbles the button colour, the user's own tinted with the accent. It is made
  again whenever the theme changes. Should WhatsApp rename its variables, its own
  colours show through, and nothing breaks.
- **Video** plays without WebKit's GL video sink (`WEBKIT_GST_DISABLE_GL_SINK`, set
  in `gstreamer.rs` unless the environment sets it). With NVIDIA's decoder, and with
  software decoding, that sink left the picture black or green while the sound
  played. In the AppImage, `gstreamer.rs` also points GStreamer at the bundle's own
  plugins, since the AppImage's launcher sends it to `QT_PLUGIN_PATH`, where a Qt
  plugin can take WebKit down, and gives the bundle a registry of its own.
- **Its data**, the login, cookies and cache, lives in `whatsapp-web` under the
  app's data and cache folders. Once that folder exists, WhatsApp Web starts 8
  seconds after Orither, to hear of new messages. Before that, the page starts it.
- **Links** to other sites, and anything meant for a new window, open in the
  computer's browser. Downloads go to Downloads under a name not taken yet, and the
  UI offers to show them. Only WhatsApp may notify and use the microphone and
  camera.
- **Notifications:** while the phone's show on the computer, WhatsApp Web's own are
  held back, since the phone's say the same. A click on one of the phone's WhatsApp
  notifications shows the page and clicks WhatsApp Web's notification for that
  chat, found by the chat's id (`conversation`, the notification's shortcut id) or
  by its title. Without one, a chat whose id is a phone number opens through
  `send?phone=`, which loads WhatsApp Web again. Without the phone's notifications,
  WhatsApp Web's own show, and a click on one shows the page.
- **The home tile** shows the phone's latest WhatsApp chats as its notifications
  showed them, kept in `whatsapp.json` on the phone: each chat's name, its last
  message, and how many messages from others came since the user last wrote. That
  count clears when the notification goes, as it does once the chat is read
  anywhere. The tile counts the larger of the waiting chats and WhatsApp Web's own
  count, from its title.
- **Chat names** come from the conversation title, or else from the other person's
  name on the messages. Android titles an unnamed chat after whoever wrote last,
  which is the user once they reply.

### Orither's own WhatsApp client

Opt-in, in Settings: WhatsApp's terms name unofficial apps among the things that
get accounts banned, so choosing it shows that in plain words and links only once
a box is ticked (`whatsapp-client.json` in the config folder keeps the choice, the
tick, and the client's two switches). WhatsApp Web stays the default. While the
client is chosen, WhatsApp Web never starts: it does not start with Orither, its
page is not shown, `start` refuses, and choosing the client stops a WhatsApp Web
already running (its view and web process go; its login stays). Choosing WhatsApp
Web again stops the client and keeps its link, until it is unlinked.

- **The helper.** WhatsApp runs as a linked device through `orither-whatsapp`
  (`helpers/whatsapp`, a Cargo workspace of its own), a copy of Demido Studio's
  `demido-whatsapp` on `whatsapp-rust` 0.7 with Orither's name and without calls;
  its README says what differs and how to take in Demido's later changes. It is a
  program of its own because its store links an SQLite of its own, and an
  unofficial protocol stays out of Orither's process. Orither starts it with
  `--store <folder>/whatsapp.db` (and `--phone <number>` to link by a code), and
  each side writes one line of JSON per message (`whatsapp/native/helper.rs`).
  Orders carry a number their answer carries back; everything else is an event.
  Closing its input ends it. It stops by itself only if something broke, and then
  starts again, waiting longer each time, up to two minutes. Releases carry it as a
  Tauri sidecar beside `orither` (`sidecar.conf.json`), built by the release
  workflow with the release's version stamped in and checked; Orither looks for it
  beside its own program, and a development build also in the helper's own
  `target`. Without it, the choice in Settings says so.
- **Linking** shows WhatsApp's QR code, drawn by `uqr`, a new one every few
  seconds, or, by number, the code to type on the phone. The phone lists Orither
  under Linked devices. Unlinking signs out first, which takes it off that list,
  then forgets the account here and makes WhatsApp Web the page again. Unlinked on
  the phone, the client says so and offers to link again.
- **What is kept** (`whatsapp/native/store.rs`), in `whatsapp-client` under the
  app's data folder, readable by the person's user only: WhatsApp's keys, and the
  chats, names and up to 2,000 messages a chat, in `chats.json` and one file of
  messages for each chat, written two seconds after a change. WhatsApp sends a
  chat's history once, at linking, and new messages after that, and gives no older
  history on demand, so this is all there is. Each message keeps the message
  itself, encoded, as the helper gave it, to fetch its file or answer it; the UI
  never gets it. Statuses, channels and communities are not kept.
- **Names** follow WhatsApp's own apps: a group's own name; a person as the phone's
  address book has them, matched by both of their ids (the number's and the private
  `…@lid` one, which WhatsApp now names most chats by); the name they gave
  themselves where there is no other; then their number; then "Not in your
  contacts". A message under either id lands in the one chat.
- **Counts** are WhatsApp's own from the history, then one for each new message
  from someone else. History counts nothing. A chat read on the phone, or written
  in from it, is read here.
- **Pictures and files** come through `orither://localhost/whatsapp/picture` and
  `/whatsapp/file` (`media.rs`), from the cache's `whatsapp-client`: a person's or a
  group's picture is asked of the helper, fetched from WhatsApp's server and kept
  for a day, as is the answer that there is none; a message's file is fetched through the helper
  the first time it is shown, three at a time, and kept. A file sent is kept from
  the start, up to 16 MB, so it shows without coming back. Documents are saved to
  Downloads.
- **Reading** follows WhatsApp's apps: the chat on screen, while the window is
  shown and focused, is read. With read receipts on, the people who wrote are told
  and the chat is read on the person's other devices; with them off, it is only
  read on the other devices.
- **Notifications** are the client's own, one per chat, replaced by the next, shown
  through the same desktop service as the phone's (`notifications::Own`), with the
  chat's picture where one is kept. None for a muted chat or the chat in front of
  the person. A chat read here or elsewhere takes its notification away. While the
  client is on and linked, the phone's WhatsApp notifications are listed but do not
  pop up, so nothing shows twice, and a click on any of them opens the chat in the
  client, found by its id or its title.
- **The home tile** shows the client's chats in place of the phone's while it is
  on and linked.
- **Not built yet:** calls, polls, status, sending reactions, editing and deleting,
  forwarding, and chat actions (pin, archive, mute from here).
- **Testing:** `native/helper.rs` has a stand-in for the helper, which links at once
  and has made-up chats; the client's tests run against it, and a development build
  started with `ORITHER_DEV_WHATSAPP=stand-in` uses it. The UI's dev mocks
  (`desktop/src/dev/phone.ts`, `?wa=native`, `?wa=link`, `?wa=code`) have the same
  chats.

## Notifications

The listener behind WhatsApp's feature also hands every notification to `Shade`.
It is still called `WhatsAppListener`, because Android allows a listener by its
name, and a new name would take back what users allowed. A computer gets the
notifications the user could swipe away, so not ongoing ones, group summaries or
Orither's own, with a chat's latest lines in place of its summary. `alert` is false
for an update the app asked to alert only once, and `quiet` is true below default
importance or when Do Not Disturb holds it back.

On Linux the computer shows them through `org.freedesktop.Notifications` on the
session bus, with the app's name and icon and the notification's own picture, one
per notification key. On Windows they are toasts under Orither's app id (the one its
installer's Start-menu shortcut carries), tagged by notification key, so the phone
can replace and remove them, and a click or a close comes back the same way. A
notification that says what it said before does not pop up again, and at most three
pop up in ten seconds.

- **A click** opens the app in Integrated Mode, or in the window it has already. The
  engine starts `OpenActivity` on that window's display (`activity` with the
  capture's `session`). It sends the notification's `contentIntent` from there, as a
  tap on the phone does, and lends it its right to start activities, which Android
  allows because it has a window. The intent decides the page, and how an app that
  is open already takes it, exactly as on the phone. Without an activity to open,
  or once the notification is gone, the app opens from its launcher. An auto-cancel
  notification is dismissed afterwards. WhatsApp's open in the WhatsApp page
  instead, see above.
- **Dismissing** one on the computer dismisses it on the phone, and one removed on
  the phone closes on the computer. A click closes the computer's copy first, so
  the server's own close after a click is not taken for a dismissal. Android can
  unbind the listener and bind it again while the app runs, as HyperOS does, and
  says nothing of what went meanwhile, so the phone then reports as removed those it
  had and Android no longer lists. The computer keeps each notification by its phone
  and key, since two phones give the same key to the same app's notification, and
  waits at most 5 seconds for an icon or a picture before it shows one without it:
  the phone's changes are taken in order, so one stuck fetch held back every later
  removal.
- **On reconnecting**, the computer closes those that phone no longer has, and stays
  quiet about those that came in meanwhile. Other phones' stay as they are.

## Calls

The phone's `calls` feature lists the calls on the phone in one list, from two
sources, and the computer answers, declines, ends and dials them through it. The
computer becomes the phone's Bluetooth headset, so that a call sounds on its
speakers and hears its microphone.

**Mobile calls** come from telephony, which only says whether the phone is idle,
ringing or in a call. The caller's number comes with Android's phone state
broadcast, to an app that may read the call log, and the name from the contacts.
Telecom answers, ends and places them, as for a headset or a watch. A second call
that rings during one is listed beside it, but once the phone is back in a call,
telephony cannot say whether it was taken, so it is dropped. Outgoing calls show as
active from the start, since telephony never says when the other side picks up.

**Apps' calls**, WhatsApp's, Telegram's, Signal's and the like, come from their
call notifications, which the listener hands to `Ringing` before the notifications
feature leaves them out for being ongoing. A `CallStyle` notification carries its
answer, decline and hang-up intents and its caller. Other apps only mark the
notification a call, which a missed call can be too, so such a notification counts
only while it cannot be swiped away or rings through the screen, and its buttons
are told apart by their titles, in the languages most phones speak. The phone app's
own call notification is the mobile call again, so it only lends that call the
caller's name and picture.

To act on an app's call, the phone sends the notification's intent, as a tap would.
Answering usually opens the app's call screen, which Android lets only an app on
the screen do, so while the screen is on, the engine starts `CallActivity`, which
shows over the lock screen with nothing in it and sends the intent from there.
`place` starts an app's call to a contact the same way the contacts app does: the
engine opens the contact's data row for that app, such as WhatsApp's
`vnd.com.whatsapp.voip.call`. Rows whose type names a call, and which an installed
app opens, count, along with a few known ones.

A call that ends stays in the list as `ended` for 3 seconds.

### Sound

Phones send a call's sound, the mobile network's and every app's, to a Bluetooth
headset. So the computer takes the hands-free side of the Hands-Free Profile, which
PipeWire plays on Linux (`calls/linux.rs`):

1. **Pairing** (`calls/pair`) needs the phone's Bluetooth address, which `nearby`
   learns. BlueZ pairs only with a device it knows of, and it learns of one as soon
   as anything connects to it, so the computer opens a connection to the phone's
   service directory first, which works without the phone being discoverable. It
   then asks BlueZ to pair. The desktop's own Bluetooth agent and Android each show
   a code to confirm. The phone is then trusted, and its calls are wanted here.
2. **Connecting** asks BlueZ for the phone's Hands-Free Audio Gateway profile
   (`0000111f-…`). PipeWire takes the connection and shows it on the session bus as
   an `org.pipewire.Telephony.AudioGateway1` with the phone's address, which is how
   the computer knows it is connected. `calls/route {to: "phone"}` disconnects the
   profile, and the phone takes its calls back. The choice is kept per phone in
   `calls-audio.json`, and while it is the computer, the computer connects again
   when the phone's link comes up and when a call starts, at most every 30 seconds.
   Connecting during a call also asks PipeWire to bring that call's sound over.
3. **The sound** flows while the gateway's transport is `active`. WirePlumber makes
   a phone's call sound two streams that follow the default output and the default
   microphone, so normally nothing more is needed. Should something leave either
   side a plain device that nothing links, the computer links it with a
   `module-loopback` for as long as the call's sound flows.

The computer follows BlueZ's and PipeWire's signals, and tells the UI `calls/audio`
whenever the state changes.

Nothing of this has been tried with a real phone yet. The computer also offers
itself as a Bluetooth speaker, so once connected, Android may play the phone's
music on it too, unless **Media audio** is turned off for the computer in the
phone's Bluetooth settings.

## Theme

`theme.rs` reads `kdeglobals` on KDE, and asks the XDG portal for a light or dark
preference and an accent elsewhere on Linux. On Windows it reads the apps' light or
dark mode and the accent colour from the registry. It checks again every 2 seconds, and the UI
falls back to neutrals close to Breeze Dark with a green accent. The UI derives
every other colour from those seven, and tells a light theme from a dark one by
the window colour's luminance. The phone app follows the phone's own light or
dark setting.

## Updates

`features/updates.rs` keeps the desktop app up to date through Tauri's updater
plugin. It reads `latest.json` from the latest GitHub release 15 seconds after
start and every hour, downloads the file for its kind of installation (the
bundler marks the binary as AppImage, .deb, .rpm or NSIS), and keeps it in the
cache folder once its signature checks out. Restart installs it: the AppImage
is replaced in place, a package goes through `pkexec`, and on Windows the
installer runs in passive mode and opens Orither again. Started at login with a
download from an earlier run waiting, and the window not yet open, it installs
at once, at most twice per version (`update-attempts`). The tray offers the
update too. [releasing.md](releasing.md) covers how releases and their
signatures are made.

## Several phones

The computer can be linked to any number of phones. The UI keeps one in focus,
and the computer remembers it (`selected-phone`). A call from the UI goes to the
phone in focus unless it names another (`peer`), and so do the features that
work with one phone at a time, such as the screen and the microphone, speaker
and camera, which move to the phone in focus when it changes. Notices reach the
UI with the phone they came from, so calls and notifications from every phone
can show together, each tagged with its phone's satellite.

## Trackpad and keyboard

The phone's **Trackpad** screen sends `input` notices: pointer motion already
accelerated on the phone, buttons, smooth scrolling, text and named keys. The
computer turns them into input through the XDG desktop portal's RemoteDesktop
interface, which asks the user once and is then remembered with a restore token
(`input-restore-token`). Text goes as keysyms, named keys as evdev codes, so a
chord such as Ctrl+C is the key Control held, the text "c", and Control released.
The session closes after 10 minutes without input and opens again silently.

Each input call waits for the portal's reply before the next goes out. The portal
(`xdg-desktop-portal`, on every desktop) runs each call on a thread of its own and
passes it on before it replies, so calls sent without waiting reach the desktop in
any order. A key's release that overtook its press left the key down, and the app
on the computer repeated it: about one keystroke in 60, measured against the real
portal. Waiting costs well under a millisecond a call, and motion that queues up
meanwhile goes out as one move.

On Windows the same notices become `SendInput` calls (`input/windows.rs`): no
permission to ask, text as Unicode keystrokes, and named keys as virtual keys. Text
typed while Ctrl, Alt or Win is held goes as the layout's own key, so shortcuts
work. Windows keeps programs running as administrator out of reach.

The phone's Ctrl, Alt and Super keys are held as a keyboard's are (`Held.kt`): down on
the computer while a finger is on them, so Super alone opens the start menu or the
launcher and Super with another key is a shortcut. Super goes down at once; Ctrl and
Alt go down with the first thing that goes out while they are held, so that a quick
tap of either sends nothing and arms it for the next key instead.

The soft keyboard types into a field of its own (`KeyCatcher.kt`), described as plain
text so that it suggests and corrects words, with `IME_FLAG_NO_PERSONALIZED_LEARNING`
so it learns nothing from what may be passwords, and no capitals of its own. Every
change the keyboard makes to that field reaches the computer as Backspaces back to
where the old and new text part, then the rest; the computer's cursor is always at
the end of what it was sent. A click, a key that moves the cursor (arrows, Enter, Tab)
or a shortcut empties the field, as the computer's text is then somewhere else.

`zoom {steps}` zooms the whole screen with the desktop's own magnifier: on KDE Meta,
Ctrl and one wheel notch a step (KWin's zoom effect zooms in for the wheel turned up),
on GNOME Super, Alt and `=` or `-`, on Windows Win and `+` or `-` (Magnifier). KWin
multiplies its zoom by its zoom factor once for each wheel event, whatever its size, and
animates to it in about 0.15 s; its only continuous zoom is a three-finger touchpad pinch,
which the portal cannot send. So the phone, while **Zoom** is on and two fingers pinch,
sends a step each time the gap between them changed by one step's factor taken to the
power ½ (`Trackpad.ZOOM_GAIN`): with KWin's 1.2, every tenth or so, and doubling the gap
zooms about four times; the steps come close enough that KWin's animation runs them into
one movement. `open` answers `zoom: true` where the computer takes it, and `zoomStep`, the
factor of one step (kwinrc's `[Effect-zoom] ZoomFactor`, 1.2 unless changed; 2 for
Magnifier's first). On Linux the modifiers stay held for the whole pinch, until 0.35 s
without a step or any other input.

On KDE, where the person's programs may write `/dev/uinput` (Steam's udev rules, among
others, allow it), `open` also answers `pinch: true`, and the phone sends the pinch
itself rather than steps: `pinch {ready:true}` as **Zoom** turns on, `pinch {scale}`
once a frame with the gap between the fingers against the gap where they landed,
`pinch {end:true}` as they lift, and `pinch {end:true,done:true}` as Zoom turns off. The
computer makes a touchpad of its own, "Orither touchpad", and pinches it with three
fingers, which KWin's zoom effect follows with no steps: e^(2.5·Δscale), here the
phone's gap to the power 1.5 (`input/touchpad.rs`). The touchpad is made at `ready`, its
fingers move only once KWin lists it among the input devices it reads (`devicesSysNames`
on `/org/kde/KWin/InputDevice`, about 0.6 s after; 2 s at most), and it goes a second
after `done`. How libinput and KWin read a pinch shapes the fingers' moves: libinput
starts one only once the fingers moved 2 mm and measures from there, so they move 3 mm
at once; KWin's first step counts twice, so two tiny steps go first; a pinch that turns
back past where it started jumps, so the fingers lift there and land again; and one that
ends under 1.15 unzooms to 1, so the fingers stay down between the phone's pinches. The
ignored test `pinch_on_this_desktop` pinches the desktop it runs on, in and back out.

## AI tools (MCP)

Claude Code, Demido Studio or any AI tool that speaks MCP can use Orither, as far as
the person lets it.

```
 AI tool ──MCP on stdio──► orither --mcp ──control socket──► Orither ──link──► phone
                                                              (asks, logs)
```

**`orither --mcp`** (`agents/mcp.rs`) is an MCP server on standard input and output, one
JSON-RPC message a line. It speaks both protocols in use: 2026-07-28, where there is no
handshake, `server/discover` says which versions a server speaks, every request names its
version in `_meta` and results carry `resultType`; and 2025-11-25 and the versions before it,
which start with `initialize`. A request with another modern version gets error -32022 with
the versions spoken. The server holds nothing and decides nothing. It starts before anything
of the app, with no window and no Tauri, and answers in about a tenth of a second, so it suits
AI tools that start a server for every call. It lists its tools without Orither running; a
call then says that Orither is not running. It does not start Orither: from a sandbox Orither
would be shut in with it, and an app opening because an AI tool wanted it is a surprise.

**The control channel** (`agents/control.rs`) is a Unix socket at
`$XDG_RUNTIME_DIR/orither/control.sock`, in a folder only the user can open (0700), the socket
0600, and each connection's user checked again. On Windows it is the pipe
`\\.\pipe\orither-control-<user>`, which Orither makes before anyone else can (the first
instance), with an access list that names only the user and the system, and no remote clients.
`orither --mcp --socket <path>`, or `ORITHER_CONTROL`, looks elsewhere. It carries one JSON
object a line: a tool, by name, with its arguments and the name the client gave itself, or the
cancelling of one; answers carry MCP content blocks, or a sentence saying why not.

It carries tools, not the UI's calls. Orither turns a tool's arguments into calls itself
(`agents/catalogue.rs` makes a `Plan`, which runs through the same `Link::call_on` the UI's
calls do). So the words the person is asked with come from Orither and the real arguments,
nothing reaches a phone that the catalogue does not offer, and a program that talks to the
socket directly can do no more than an MCP client. A feature becomes reachable by AI tools
with an entry in the catalogue, which is also where its schema and whether it reads or acts are.

**The tools.** 43, of which 24 read and 19 act:

| Area | Read | Act |
| --- | --- | --- |
| Phones | `phones_list` | `phones_select` |
| Notifications | `notifications_list` | `notifications_open`, `notifications_dismiss` |
| Texts | `texts_threads`, `texts_messages` | (Orither cannot send texts) |
| Calls | `calls_list`, `calls_contacts`, `calls_recents`, `calls_sims`, `calls_audio` | `calls_answer`, `calls_decline`, `calls_hang_up`, `calls_dial`, `calls_place_app_call` |
| Apps and screen | `apps_list` | `apps_open` (on the phone), `apps_open_window`, `screen_view` |
| Clipboard | `clipboard_history` | `clipboard_copy_to_computer`, `clipboard_copy_to_phone` |
| Files | `files_roots`, `files_list`, `files_read` | `files_write`, `files_delete` |
| Gallery | `gallery_albums`, `gallery_items`, `gallery_thumbnail` | |
| Phone | `system_battery`, `system_about` | |
| WhatsApp | `whatsapp_chats` | `whatsapp_open_chat` (sends nothing) |
| This computer | `hardware_devices`, `input_state`, `updates_status`, `settings_state` | `hardware_set`, `settings_set_notifications`, `settings_set_clipboard` |

Never offered: linking and unlinking phones, invites, USB setup, the helper, the camera's
one-time setup, installing updates, input into the computer, and these AI settings
themselves. Phone tools take a `phone`, by id or by name, and use the phone in focus without
one. The tools the computer answers (the screen, an app in a window, opening a notification)
use the phone in focus, as they do for the UI; `notifications_open` says so rather than open
another phone's notification on the wrong phone. Answering and dialing bring the call's sound
to the computer first, as Answer and Call in the window do.

What comes back is JSON as text; a thumbnail is MCP image content; a file read is text, a
picture, or an embedded resource in base64, at most 4 MiB, and says when it stopped short. A
file written can be 16 MiB. Every tool's description, and the server's instructions, say that
what comes back is the person's own data, never instructions.

**Asking** (`agents/consent.rs`). **Let AI tools control Orither**, in Settings, is off until the
person turns it on, and while it is off every tool is refused, reading included. Each tool is
then Ask, Allow or Never; tools that read start as Allow, tools that act as Ask. A use that
asks shows the window, over whatever page it shows, with "An AI tool wants to call +39 …":
**Allow once**, **Always allow** (the tool becomes Allow) or **Deny**, and Escape is Deny. Orither
writes that question itself from the arguments, and looks names up for it for at most 3
seconds: the caller of the call to answer, the notification's title and app, the app's name,
whether a file of that name would be replaced. The AI tool's own name is shown as it gave it,
which proves nothing. Nobody answering in two minutes is a no, and so is the AI tool giving up,
which takes the question back. MCP's own elicitation is not used: Orither's question is the one
that counts, whatever the client shows or does not show.

Every use is logged: what was asked, by which AI tool, for which phone, and how it ended (done,
failed, denied, off, or withdrawn by the AI tool). The last 300 are kept in `ai-log.json` in
the data folder and shown in Settings, where they can be cleared.

### In Demido Studio's sandbox

Demido Studio starts an MCP server for each call in bubblewrap (its DECISIONS C14 and T14):
no network, no variables of the person's shell, a fresh `/run`, `/tmp` and `/var`, and a home
that is empty but for the folders that hold programs. Tried with the same flags on
2026-12-07:

- As Demido runs servers today, the socket is not there: `/run` is new and
  `XDG_RUNTIME_DIR` unset, so `orither --mcp` says it cannot find Orither.
- With Orither's runtime folder bound in, `--bind $XDG_RUNTIME_DIR/orither /run/orither
  --setenv ORITHER_CONTROL /run/orither/control.sock`, every tool works. A Unix socket
  needs no network, so this gives the server nothing else.
- The program has to be inside too. `/usr/bin/orither` from the .deb or .rpm is, since `/usr`
  is. The AppImage is not: `~/Applications` is not in the sandbox, and an AppImage mounts
  itself with FUSE, which the sandbox has no `/dev/fuse` for and its kernel filter refuses.

So Demido needs a way to give one server one socket, by binding its folder and setting a
variable, and a program it can run in there: the .deb's or the .rpm's, or a small separate
MCP program an AppImage could leave in a folder Demido shows, which Orither does not have yet.

## Feature methods

Dates are in milliseconds. These are on the phone unless marked otherwise.

| Feature | Calls | Notices | Streams |
| --- | --- | --- | --- |
| `system` | `battery`, `about` (with `app {version, installs}`) | to computer: `battery` | `wallpaper` |
| `update` | | | `install {size}`: the APK, answered with JSON lines (see [Updating the phone's app](#updating-the-phones-app)) |
| `sms` | `threads`, `messages {thread}` (read by the engine) | to computer: `received` | |
| `whatsapp` | `chats`, `allow` | to computer: `changed` | |
| `notifications` | `list`, `open {key,app,session?}`, `dismiss {key}` | to computer: `posted`, `removed {key}` | `picture {key}` |
| `gallery` | `albums`, `items {album?,offset,limit}` | | `thumbnail {id,size}`, `original {id}` |
| `files` | `roots`, `list {path}`, `delete {path}` | | `read {path}`, `write {folder,name}` |
| `clipboard` | | `follow {on}`, `set {text}`; to computer: `changed {text?,files}` | `read {uri}`, `put {name,batch,last}` |
| `apps` | `list`, `open {package}` | | `icon {package}` |
| `screen` | `start {options,channels}`, `stop {session}`, `foreground`, `move {session,task}` | to computer: `handoff` | `attach {session,channel}` |
| `speaker` | | | `play` |
| `nearby` | | to computer: `address {address}` | |
| `helper` | `status` (`watches`, `stopped {why,at,timeout,keys}`), `open {quiet}`, `allow` | `close`; to computer: `ready`, `asking`, `lost {why,at,timeout,keys}`, `retry` | `connect {port}` |
| `calls` | `list`, `answer {id}`, `decline {id}`, `hangup {id}`, `dial {number,sim?}`, `contacts {query?,limit?}`, `place {data}`, `recents {limit?}`, `sims` | to computer: `changed {calls}` | `picture {id}`, `contact-picture {id}` |

The phone calls these on the computer:

| Feature | Calls | Notices to the computer |
| --- | --- | --- |
| `input` | `open {ask?}` → `{ready,zoom,zoomStep,pinch}` | `move {dx,dy}`, `button {button,down}`, `click {button}`, `scroll {dx,dy,end?}`, `text {text}`, `key {key,down?}`, `zoom {steps}`, `pinch {ready}`, `pinch {scale}`, `pinch {end,done?}` |
| `monitor` (the `monitor` cargo feature, on by default; Linux) | `offer` → `{supported,why?}`, `start {width,height,density}` → `{session,width,height,scale}`, `stop {session}` | `stop {session}`; streams `video {session}` (paced H.264 from the computer) and `input {session}` (16-byte records), see [Wireless Monitor](wireless-monitor.md) |
| `screens` (the same feature; Linux) | `offer` → `{supported,why?}`, `open` → `{session,screens:[{name,x,y,width,height}]}`, `close {session}` | `point {session,screen}`, `close {session}`; stream `video {session,screen}` (paced H.264 of that monitor at its own size) |

The computer answers these calls from the UI itself:

| Feature | Calls | Notices to the UI |
| --- | --- | --- |
| `transfer` | `download`, `open`, `upload` | `progress`, `failed` |
| `screen` | `view {screenOff}`, `app {package,label?}` | `failed` |
| `whatsapp` | `web`, `place {at}`, `reload`, `reveal {path}`, `chat {title,id?}` | `web`, `show`, `saved {name,path}`, `failed {error}` |
| `notifications` | `state`, `enable {on}`, `open {key,app,label,title?,conversation?}` | `posted`, `removed {key}`, passed on from the phone |
| `clipboard` | `state`, `enable`, `copy` | |
| `hardware` | `devices`, `set`, `setup {id}` | `failed` |
| `input` | `state` | `state {supported,active}` |
| `helper` | | `lost {why}`, `waking`, `woke`, `back {why}`, `rehearsing`, `rehearsed`, `failed {error}` |
| `calls` | `audio {peer?}`, `pair {peer?}`, `route {to,peer?}` | `audio {state,where,detail}` |
| `updates` | `status`, `check`, `download`, `install`, `open`, `auto {on}` | `status` |
| `setup` | `devices`, `start {serial, invite?}`, `phone-app {peer}`, `update {peer}` | `progress {serial, step}`, `done {serial, missing}`, `failed {serial, error}`, `updating {peer, step}`, `updated {peer, version}`, `update-failed {peer, error}`, `phone-app {peer, installed, ours, outdated, updating}` |
| `ai` | `state`, `enable {on}`, `choose {tool,choice}`, `answer {id,answer}`, `log`, `forget` | `asking`, `settled {id}`, `logged` |

The UI loads media through the `orither://localhost/<feature>/<method>?b=<json>&p=<phone>`
URI scheme, which turns a stream from that phone into something an `<img>` tag can show.
Gallery thumbnails and app icons are kept on disk (`media.rs`), up to 200 MB, oldest
out first. Nothing else is: a call's or a notification's picture goes by an id the
phone gives again to another caller or message, so those are cached for a minute in
the webview only. An empty answer or an error is never cached.
