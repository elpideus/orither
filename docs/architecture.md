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

### What a phone says is data

A linked phone may be broken into, so nothing it says becomes a path, a command or an address
here before one checked place has seen it:

- **An app's name** (`screen/package.rs`): letters, digits, `_` and `.` only, as Android has them, with
  no dot first. It names the app's icon, its menu entry, its window's id and what `--open-app` is
  given. The app's label is words only: no control character of it reaches the entry.
- **A file's name**: see [Files from the phone](#files-from-the-phone).
- **The command that starts its engine** runs over adb only on the phone with the very install it
  names (see [The engine](#the-engine)), so on no other phone that is on the cable.
- **A notice** that no Rust feature takes on reaches the window only if `link.rs` lists it
  (`FROM_PHONES`). A new one that a phone sends to the window goes on that list. The rest the window
  hears from this side alone: that a file was saved, or that an AI tool asks for something.
- **A path** never comes from a notice. The window has a number for what was saved (`transfer/saved
  {id,name,count,folder}`), and "Show" (`transfer/show {id}`) opens what Rust keeps under it. A
  notification opens a page of the window or a folder only if it is Orither's own (`opened_by`).

### Staying connected

Exactly one session runs between two devices. The device with the smaller id
dials, and retries on a backoff of 1, 2, 5, 10, 30 and 60 seconds, or on a phone 1, 2, 5,
10, 30, 90 and 300. The other side
can only *ring* it, on a separate ALPN, to say it should dial now. A ring pings
any existing session and only replaces it if the ping fails.

Close code 1 means the pairing has ended, and the receiver forgets the peer.

A dial tries every way it knows side by side: what iroh's lookup and local discovery
say, and in the first three tries also where the other device last said it was and every
relay of iroh's list. After that it asks only at its own relay, to which it is connected in
any case; a computer still asks everywhere in every tenth try. For a phone whose computer is
off all this is battery spent on nobody, and the computer dials by itself once it is back:

- iroh sends every packet of a dial to every address it was ever given for that device, and
  forgets them only a minute after the last dial. So a phone's pauses become longer than that.
  To name fewer addresses in the later dials saves nothing while the pauses are shorter:
  030f62a tried that, and claimed a hundred packets a minute that were never saved.
- A phone asks for others on its network once a minute, where iroh does it every second. It
  is found as soon as before, since a computer keeps asking every second, and a phone answers
  that at once.

To know where the other is, both sides put their relay and their own addresses into the greeting
(`Hello.at`), and say them again as the notice `link.place` when they change while a
session runs. They are hints: at most 8 of 128 characters, only iroh's own relays, kept
in `places.json`, replaced as a whole by what is said next, and forgotten along with the
device. Whoever answers there still has to prove its id. For the same reason a device
takes the same UDP port again at each start (`port`), and another one if something else
has it.

A dial starts over, and a wait between dials ends, when this device's network changes:
because Android says so (`Node::network_changed`), because another address leads out of it,
or because its relay is back after 2 seconds or more without one. Without that a dial that
began before the network was there again would run out its 20 seconds. iroh reports much
more than that: that it prefers another relay, or that the router gives this device another
port on the outside, which a mobile network does all the time. The linked devices are told,
and the dials go on as they were (`News`): to start over costs a phone hundreds of packets,
and neither says anything about whether the other one is there.

On a change of network it also asks each session over the
network, after a second and a half, whether it still answers, and ends one that does not
within 2 more. By itself a lost session lasts until it has heard nothing for 30 seconds,
and one whose connection recovered can stand still for as long, behind a message that went
the lost way. Asked right away, a session that iroh is moving to the new network arrives
there half a second later; after 10 seconds without any network nothing moves, and it asks
right away. A session that carries as much as a file does is left alone: on
a slow link its answer can wait for seconds.

The other side may still hold the lost session as well. A device rings only when it has
none, so a ring ends a session here at once when it is older than any ring that can be under
way. A younger one may be what the ring asked for, and is asked first.

### When the network endpoint goes deaf

`node/network.rs` can make the endpoint on the network anew while the node runs. Linked
devices stay linked, and cables and Bluetooth streams stay up; only sessions over the
network end and come back. It does so:

- **When it hears nothing any more.** On a change of network iroh closes its sockets and
  opens them again at the same port. If that port is still taken, as on Android's
  emulator, iroh does not try again (its issue 4656), and the endpoint is deaf from then
  on. So after each change, and when a session ends, the device sends a byte to its own
  port and looks whether iroh counted it.
- **When it ended by itself.** iroh shuts an endpoint down, without a word to its user,
  when all its sockets fail 8 times in a row.
- **When it reaches nobody.** 2 seconds after a change of network, or after the last session
  was ended for its silence, as iroh waits longer and longer between its tries to reach a relay,
  up to half a minute, and does not start over when the network is back. If a relay
  answered since the change, or a dial of either side got through, the endpoint works. Then after a
  minute in which neither a linked device nor its relay was there, after 5 and 30 more, and
  every 6 hours. That no device is there is no reason by itself, as most likely they are off.
  Only a session starts the count again: after three endpoints for nothing a change of
  network leads to another only 1, 5 and then 30 minutes after the last. So a night with the
  computer off costs a phone no endpoint on a network that works, 4 on one that leads
  nowhere, and at most 25 on a Wi-Fi that comes and goes all night. Nothing happens
  while the system knows no way out. A change of network is what Android reports, or
  another address of this device leading out; the endpoint's own addresses come and go.

The old endpoint is not closed, but let go of by everybody that uses it (`until`), which ends
it at once. To close one takes iroh several seconds, and cut off in that it stays connected
to the relays under the id that the new one has too. They then hand it what is meant for the
new one, and it refuses that.

A session that runs is never cut for this. Only a deaf endpoint is replaced under one, as
its session can only limp along over a relay or Bluetooth, and not while that carries
a call, a file or a picture. Sessions over a cable are on another
endpoint and notice nothing.

iroh starts a process on Android, `ip`, whenever an endpoint is made or the network changes.
That has been seen to block its thread for good, though only in the arm64 app under an
x86_64 emulator (testing.md). Endpoints are therefore made on threads of their own and
given up after 5 seconds, so that the next try gets its turn. The same process after a
change of network runs inside iroh, where only another endpoint helps.

One cause is dealt with at its root as well: iroh before 1.6 passed on the packets for all
its relays through one queue, and a relay it could not reach held up the others, for up to
30 seconds after an outage.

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

A swap is told as "connected" alone. The side that accepts ends the old session as soon
as it has the new one, and that can reach the side that dials before the answer on the
cable does. So a session that ended because it was replaced is only told as gone, and
only dialed again, once no new connection of that device is being taken any more
(`Node::end_of`, `Taking`). Every other end is told at once, and a cable pulled out in
the middle ends the taking within 0.1 s.

adb's server tells the computer of each phone as it comes and goes (`adb/list.rs`), and
is only asked while a linked phone has no cable or the setup screen is open, and USB
shows a phone with an adb interface, so it is never started for nothing. Phones adb
reaches over the network are left out. A phone whose app does not answer (an older
version) is tried again 10 s later, then ever more seldom, up to every 5 minutes.
`ORITHER_TEST_CABLE=1` skips the USB check, for the emulator.

On the cable the screen starts at 16 Mbit/s and 2560 pixels, the camera at 8 Mbit/s,
and the Wireless Monitor and the computer's screens at up to 40 Mbit/s.

### What stands in the way

`Node::diagnose` says why a linked device does not answer, or answers over a detour, within 3
seconds (`node/diagnosis.rs`). It tries once more to reach the device, and meanwhile looks whether
the relays and the lookup service take a connection. It gives a reason only when that is certain:

| reason | said when |
|---|---|
| `fine`, `kept_apart`, `indirect` | the two are connected. Over a relay it is `kept_apart` if both are certainly on one network: with IPv4 they have the same address outside and neighbouring ones inside, with IPv6 the same /64. |
| `no_network` | this device has no address that leads anywhere |
| `no_internet` | no server's name was found, or the system knows no way to any |
| `no_servers` | the lookup service takes a connection, and none of the relays does |
| `versions` | the other device answered just now, with a protocol this one does not speak. `older` says which of the two is behind and needs the update. |
| `no_answer` | this device is connected to its relay, a relay takes connections right now, and the other device does not answer. It may be off, asleep or offline: nobody can know. |
| `not_known` | anything else, such as a page to sign in at, or a firewall that lets nothing out |

The computer gives them words in `features/diagnosis.rs`. The phone words them itself, and knows
more from Android, such as that a Wi-Fi wants a sign-in.

The computer adds one of its own, `removed`: the phone is on the cable, and Orither is not on it any
more (`setup::is_gone`). It takes the phone's mark, see
[One phone, linked twice](#one-phone-linked-twice). While such a phone is on the screen, its page and
Home say so and offer the setup. Nothing is installed by itself, since the person removed it. Without
the cable nobody can know, so `no_answer` names it as one possible reason.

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
4. It rechecks every 120 seconds, and right after a disconnect. It skips a phone that
   has a local route, a cable or such a link already, whatever the other phones have.

Measured between a POCO F7 and a Linux computer: the link is up in about 3 seconds,
with a 55 ms round trip, and carries **64 KiB/s (about 0.5 Mbit/s)**. `screen.rs`
lowers the video to 350 kbit/s at 960 pixels on this route, and the camera to
350 kbit/s. On the other routes the screen starts at 8 Mbit/s (local), 6 Mbit/s
(internet) or 4 Mbit/s (relay), and the camera at 4 or 2.5 Mbit/s.

`bluer` 0.17 returns from `connect` before the connection is up. `nearby/linux.rs`
works around that in `settled`, by waiting for the socket to turn writable.

### Pairing

Two devices are linked over the USB cable between them, and in no other way. Setup on the
computer (see "Setting a phone up over USB") holds a `Linking` (`Node::start_linking`) while it
works. As long as there is one, the computer also takes a cable from a phone it does not know;
the cables of phones that did not link are let go when the last one is dropped. The phone always
keeps up to four streams from computers it does not know, and a fifth takes the place of the
oldest.

`Linking::key` makes a key for the phone at the end of one cable: 26 characters, 130 bits, drawn
anew each time. adb hands it to that phone's app (`Node::join`), which looks for the computer on
its cables for 30 seconds. Over the cable's own endpoint and the protocol `orither/pair/2` each
side then proves with a keyed BLAKE3 hash that it holds the key. Both use their permanent identity
there, and a proof is made over the id of the device that gives it, so it is of no use to anybody
else. BLAKE3 turns the key into the hash's key directly: there is nothing to guess, so nothing
has to be slow.

- **A key works for one phone, once, for 5 minutes, and for as long as its setup lasts**
  (`node/linking.rs`). Making another for the same phone ends the one before.
- **It works over the cable only.** The endpoint that has the network, the relays and Bluetooth
  does not offer the protocol, so a device there hears that nobody speaks it, key or not.
- **One wrong proof ends the key**, and the cable too if the phone is not linked. Only an
  introduction read to its end counts, and no handshake that fails. The phone says within
  seconds that it was turned down, and setup makes another key by itself, three times at most;
  then it says why it stopped. A key that ended is remembered until its 5 minutes are over: a
  phone that still tries it hears "no key" and does not cost the new one its only try.
- **A joiner that says nothing holds up nobody**: 10 seconds at most, and others are heard meanwhile.
- **A key is never logged**, on either side (`tests/linking.rs` looks through every trace).

The computer saves the phone before it replies, and the phone saves before it hangs up, so neither
side can end up linked alone. The computer hears the phone hang up with `paired`; if the cable
breaks before that, the phone may have saved it or not. The key then stays good for that phone,
and the first session, or its refusal, settles it. Until then the computer does not show the phone
as linked. A phone that is linked already and links again stays linked throughout, with its session.

On the phone, linking starts from the computer's end of a USB cable and nowhere else (see
"Setting a phone up over USB"): the app has no field for a code, no camera for one, and
follows no pairing link. Up to 0.6.5 a code or a QR code linked two devices over the network, and
nothing is left of that: an old app on the cable is updated before it is linked.

### The clean start

0.7.0 begins like a first installation, on both sides. At its first start over what an older
version left, all that Orither keeps goes, once, and each phone is linked anew with its cable. So
nothing has to read what an older version wrote, but for the WhatsApp helper's `login.rs`, which
opens an account of 0.6.5 so that it can be signed out.

**On the computer** (`fresh.rs`, the first thing `setup` in `lib.rs` does, before the link, the
features and the window). What it may delete is named there, in five lists, and is inside Orither's
own data, settings and cache folders; besides them only the phone apps' entries in the programs
menu, which are told by what is in them (`fresh/menu.rs`). A name in no list stays, a link goes
without what it leads to, and so does everything a person saved or received, which is in their own
folders. What was set up with a password stays (the camera's module, the touchpad's rule, the
firewall's), and so does starting with the computer.

- **Once**: `data-form` in the data folder says that the data is of 0.7.0 or later, whatever the
  version, and is written last. A new computer gets it at once. "Had Orither before" is the
  presence of `identity.key`, which every version wrote at its first start.
- **Whole or again**: before the first deletion `starting-afresh.json` is written and flushed. A
  start that ended in the middle, by a crash or a power cut, finds no `data-form` and begins the
  clean start again before anything of Orither runs. A test ends it after every single step.
- **What must go and what may stay**: Orither does not start on old data, settings or a session of
  WhatsApp Web. Where one of them cannot be deleted, as while another program holds it on Windows,
  it tries for 20 seconds, then says so in a dialog and ends, and the next start tries again.
  Caches, logs and menu entries that cannot be deleted are named in the log.
- **WhatsApp**: an account linked to Orither's own client is first signed out at WhatsApp, by the
  helper: 6 seconds to connect and 9 to leave (`fresh/whatsapp.rs`). Offline, it goes on without,
  and the page then says that "Orither" may be logged out on the phone by hand.
- **Other processes**: a second Orither never gets here, as the single instance is settled before.
  `orither --mcp` keeps nothing and asks the running one. A WhatsApp helper left over from a crash
  holds its store; it is among what the 20 seconds are for.

The window opens then even when Orither was started with the computer, on the page for a computer
with no phone. A box there says why (`link/started-afresh`), until a phone is linked and
`starting-afresh.json` goes.

**On the phone** (`CleanStart.kt`, from `attachBaseContext`, which Android calls before the app's
providers, so before a setup over the cable can reach the app it has just updated). The phone's
key, the computers it knew, the engine's secret, the key of its own adb and all settings go, by
their names in two lists, and `data-form` in its files is written last. With the phone's storage full
that fails and the app starts all the same, but no link does until it is written. First it gives back what an
older version kept changed in Android: the time after which adb's keys expire (`KeyLimit`), and
Wireless debugging where that was on for a start of the engine. What Android was asked for stays
granted. An engine of the old version may still run: it answers to the old secret only, so to the
app no engine runs, and the launch command of the setup ends it, as it ends any.

### Windows Firewall

Windows asks once, as Orither first listens. A "Cancel" there, or an account without
administrator rights whatever it answers, leaves rules that block Orither's program for
good, and Windows never asks again; a block beats an allow. So `features/firewall.rs`
reads the rules, which needs no administrator, a few seconds after start and every ten
minutes from then on, and says `firewall/changed` when the answer changes. It counts the
rules for Orither's program that cover inbound UDP on the network profiles in use, and a
firewall that blocks what no rule allows. `firewall/allow` starts `orither.exe --elevated
allow-network` through Windows' administrator question. That copy (`elevation.rs`) takes a
task's name and nothing else: it turns off the rules that block its own program and adds one
rule, "Orither: phones on this network", that lets UDP from the local network reach it.
More tasks can join its list. Uninstalling leaves the rule, which then names nothing.

## What works on a phone

`feature/access` on the phone is the one place that knows what a computer can use there and
what is missing. `Phone` reads the facts (permissions, services, how the app was
installed, whether the engine runs) and hears when they change; `working(facts)` turns
them into a list, with no Android in it, so it is unit-tested; `Works` keeps the list
true, answers `access/list`, sends `access/changed`, and gives every other feature its
words for "can't do that yet". `access/ask {id}` opens the guide for one thing on
the phone, at once if Orither may come forward and as a notification otherwise.

An open page of the computer asks a phone again when it comes online, and at each new
connection (`link/connected`): one that was back before its old connection timed out, as after
a quick restart, was never offline here, and says nothing of what changed meanwhile. The setup's
list is read again at `access/changed` too (`Feature::access_changed`).

A thing that misses `extended` waits for the engine, and `restarts` says why that does not
run. So the computer puts that reason in its place (`withReasons` in `core/switches.ts`):
`network` has the phone ask about its Wi-Fi, `developer-options` says that the person turned
those off (the phone says so on Home and in "Check the connection", and `access/ask {restarts}`
leads to them), `wifi` and a helper about to start need nothing pressed, and only a phone that was never set up is sent to the cable.

**Two editions.** Play Protect refuses an app downloaded with a browser if its
manifest declares a notification listener or an accessibility service. So Gradle
builds two flavours with the same name, key and version: `full` has both services and
is what the computer installs over a cable; `basic` has neither, for downloads. They
differ in `src/full/AndroidManifest.xml` and the constant `FULL_APP` (`Edition.kt`), and
`access` says `full-app` for what basic lacks. `system/about` names the edition, so an
update stays in the same one.

**The accessibility service** (`feature/control`) lets a computer touch and type without
the engine, and while it runs Android lets the app open things, the microphone and the
camera from the background, also right after a restart. It listens to no events. From
Android 13 on its configuration (`res/xml-v33`) cannot read the screen either. Whether it
works is what the running service says (`ControlService.running`), not the switch in
Android's settings, which some phones leave on after they stopped it.

**The phone's screens** (`ui/`, Compose and Material 3) know the rest of the app through one
interface, `Backend`: `RealBackend` is the app, and debug builds have `FakeBackend`, which can
be a phone in any state (docs/testing.md). `Thing` joins the ids of `access` into what
people think of ("Calls and contacts"). Four pages lie next to each other (`Tabs`), and
`Travel` is where between them the person is: a finger or two springs move it, and the bar
(`Bar`) is one drawing of it, so a frame of the motion lays nothing out.

**On its side** the phone has little height, so the bar becomes a rail at the start and the sections of a page
stand in two columns where there is room for both (`Columns`, which every page is made of). Turning keeps the page,
what was typed and the place: `KeptPlace` remembers which section was at the top and how far into it, and goes back
to exactly where it was when the phone is turned back. The trackpad and the computer's screens put their bar at the
side and the extra keys at the end (`ToolFrame`), and stay the same view as they do, so nothing in them starts anew.

**Motion** (`Motion.kt`) changes only place, size and opacity, never the layout: a page or a group has its new shape
at once, and `Glides` draws each section and row from where it was to where it belongs. The same class has the
sections of a page come in one after the other when it first opens, though not after a turn or on the way back.
What leaves is quicker than what comes, everything can turn round halfway, and nothing waits for it to end. With
Android's animations removed all of it is there in the next frame.

**The first page does not wait for the link**, which can take seconds to start on a slow
phone. `Link.before` reads the computers of the last time from the link's own file, all of
them away, and `Offers` remembers which tools each one took. For the first ten seconds after
a start a computer that is away is "Connecting", and the one the person picked stays picked,
whichever answers first. **What computers use right now** comes from `InUse`, which each
feature tells when a computer begins and ends; Home shows it, and Stop there ends it.
What the person stopped (`Hardware.stopped`) stands there too, and on the page of the microphone
or camera, with "Allow again".

**The guide** (`ui/guide/`) takes the needs that are
left and shows one `Step` per screen: what the person gets, a drawing of the switch, one
button to the page that has it. `Pages` holds each maker's pages, best first, and ends in the
app's own page in the list of apps; `PhoneWords` reads what this phone calls its switches out
of its own Settings app, so the words match in every language. A step ends when `access` says
so. Android's settings open in the guide's own task, which is what lets the guide come back
in front the moment the switch is on. A switch Android keeps from apps installed from a
file takes three parts in a fixed order, since Android offers to allow it only after it
refused once. Autostart cannot be read on every phone, so there the guide asks the person.
Allowing Wireless debugging on the Wi-Fi the phone is on (`network`, see "After a phone
restart") is a step too, but only on the page "Stay connected": it would come up again on
every network. Being on no Wi-Fi at all (`wifi`) counts as nothing to turn on. The step
says "Checking…" until `Helper.checkingHere` ends, and only then whether it is on. Without the
helper Orither cannot see a "Cancel", so after 12 seconds the person may have Android ask again.

**The person's own switches.** Android lets no app hand a permission back, and the
engine never needed one. So each thing has a switch on the phone (`Switches`), for all
computers. `Features` checks it before any call, notice or stream of a computer runs,
and `Link.notify` before the phone tells one anything, whatever would do the work.
Turning a thing off ends the streams that serve it. Only a tap on the phone turns it on
again. The clipboard alone can also be kept from one computer, on its page on the phone once two
are linked: `access/list` and `access/changed` tell each computer what counts for it, so that one
says the clipboard is turned off on the phone, and the others notice nothing. adb itself is outside this: a computer that the phone lets debug it can do what
adb can.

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

**It does not survive the app.** Whoever uninstalls Orither wants it gone, so the engine
asks Android every 20 seconds whether the app is still there (`engine/Installed.kt`). Once
it was missing three times in a row, since an update may take it away for a moment, the
engine deletes `/data/local/tmp/orither` and ends.

The engine runs the scrcpy server for video, control and microphone audio, each capture for as
long as the app keeps the socket open on which it asked for it, and offers `grant`, `activity`, `bluetooth`, `clipboard` and a few more operations.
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
phone could not say.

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

**Features say so.** What the app cannot do without the engine fails in words that say
what is missing (`Works.why`), and a call that finds the engine gone on its way answers
the same instead of a refused connection (`EngineGone`). What it can do alone is in
"Everything else without the engine" below. On the phone, what the app
does only in part without the engine (apps, texts, the clipboard) reads "Partly on" while it
does not run, and one line says what starts it (`starter` in `ui/Things.kt`). `access/ask
{background}` leads through Orither's own permissions too, for notifications and nearby devices.

How to need debugging less, or not at all, is planned in
[without-debugging.md](without-debugging.md).

**It reads the texts, too** (`Texts.kt`): the app asks for no SMS access, since Play
Protect blocks any app from outside Google Play that asks for `READ_SMS` or
`RECEIVE_SMS`. The engine runs Android's `content query` command, as the shell, for
`threads`, `texts`, `newest-text` and `texts-since`: a content resolver in the engine
names the system's package as the caller, which Android refuses from the shell's
uid, and Android sends the engine no change reports either, as it is no app process
Android knows. So the app asks for new texts whenever the default SMS app posts or changes a
notification, whatever that says, and every 30 seconds while a computer is
connected (`NewTexts.kt`), and adds contact names with its own contacts permission.
From Android 15 the notification of a sign-in code says only "Sensitive notification
content hidden". Orither leaves it at that: those words are no conversation, and the
code shows only where the engine reads the texts.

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

A phone is linked with its cable, and only so. `features/setup/` watches USB and adb, says where
each phone stands (the event `setup/cable`, whenever that changes), and does the rest
once the person presses **Set up my phone**. The screen draws those states and decides nothing itself.

What it knows comes from two places. `usb/` lists phones from the system itself (Linux's
`/sys/bus/usb/devices`, Windows' SetupAPI), so a phone shows the moment it is plugged in, also with
USB debugging off, and it says the maker. `adb/list.rs` keeps one connection to adb's server
(`track-devices-l`), which says whether adb may use it. Nothing is asked in turns, and nothing reaches
the phone, until it allowed this computer.

| `at` | What it means |
| --- | --- |
| `steps` | USB debugging is off: one to three things to do on the phone, in the phone's language. Stock Android gets the way by Settings' search, which was tried there; other makers get the path row by row. |
| `driver` | Windows lacks the driver. It can look for one in Windows' updates. |
| `allow` | The phone asks "Allow USB debugging?". |
| `held` | Another program's adb has the phone. **Stop** ends one of the person's own, checked again just before; Orither never does that by itself. Linux only. |
| `connecting`, `unready` | adb does not have it yet; it cannot use it, and what to do about that. |
| `ready` | What will be turned on, row by row. Each may be unticked but the app and the link. |
| `working`, `paused` | On its way; the cable came out on the way, and it goes on by itself when it is back. |
| `stopped` | Why, and what to do. Nothing starts again by itself after a refusal. |
| `done` | What works now, and what the phone still wants to be asked for. |

The work (`work.rs`) starts from the top each time, and each step looks at what is there already, so
an interrupted setup is soon where it was:

1. `adb install -r` of the app, without `-g`, which Xiaomi's phones refuse. Play Protect and some
   makers ask the person; the screen shows the question while the phone does. Orither never answers one.
2. It turns off what the person unticked (`turn-off`), asks what is on (`access`), and gives the
   rest over adb's shell (`grants.rs`): permissions, app-ops, notification access, the accessibility
   service, the battery exemption. What the person turned off on the phone stays off.
3. It links the phone. It waits until the app has taken the cable, makes a key for whoever is at the
   end of it (see "Pairing"), and types that into the shell's standard input, so that no other program
   on either side sees it in a list of processes. It reaches the app through its provider
   `content://dev.orither.cable`, which only the shell may call. The link itself is made over the cable,
   so neither side needs a network.
4. It starts the engine, waits for it to answer, and ticks the rows that the phone says are on.
5. It asks for the way back after a restart (`helper/network`): Android asks the person once for each
   Wi-Fi whether Wireless debugging may be used there. They tick and allow it, or leave it out, and only
   then does the last row promise a restart. By itself the computer has the phone ask once more at most,
   where they allowed it without the tick. After a no, no answer, or a phone that showed no question,
   **Ask again** and **Not now** wait for them, and until then the phone's own page shows "Stay connected"
   as still open. Android 10 has no such way, and the row says that the phone
   needs the cable once after each. If the app ends meanwhile and
   its question with it, **Ask again** opens Orither on the phone, waits for the link and asks on that.

At the end it looks at whether both sides have a network (`offline`), and only then says that all of it
works without the cable.

What was asked for is kept (`cable-phones` in the settings, by phone), so a setup goes on when the
phone is back within an hour, also if Orither was started again meanwhile. A phone is known by a hash of its serial, which stays out of the UI and of the log.

What Orither's helper does is not said over a setup on the screen (`features/helper/speaker.ts`): the
setup starts the helper itself, and tells at its end what is missing.

#### One phone, linked twice

Orither removed from a phone and put back has a new key, and to the link that is another phone. So the
computer keeps a mark for each linked phone (`phone-marks`, `setup/same.rs`): a hash of its serial number
together with Android's own `android_id`, which Android makes up at a phone's first start. It reads the
mark once the phone is linked and on the cable, right after a setup or whenever the cable is in later. A
link with the same mark as a newer one goes when the newer one is connected and it is not itself. What
was kept for it goes to the new id (`Feature::replaced`, and `handOver` in the UI for what the window
keeps): its name and picture here, the choice of the phone in the window, where calls sound, the SIM for calls, the apps used most,
and on Windows that the phone may always see the screens.

Two phones made one could not be told apart again, and a link too many can be unlinked by hand. So
these stay two:

- phones with one serial number, as some makers give a whole model, or with one `android_id`, as after
  copying a system: it takes both;
- a phone that was reset, which has a new `android_id`;
- a link without a mark. Links from up to 0.6.5 have none until the phone is on the cable once with
  this version while that link still works;
- a phone where a second user or a work profile has opened Orither too. Each has a key of its own, and
  the cable does not tell whose it reached. Such a phone gets no mark.

The app answers adb's shell itself, through a content provider that checks the caller
(`feature/setup/Cable.kt`): `content call --uri content://dev.orither.cable --method link
--arg <key>` links without a question, because Android names the caller and no web
page or app can pose as uid 2000, unless the phone is locked: then it answers `locked`,
since nobody may be looking; `--method access` reads back what works, and in `granted`
every need that is met;
`--method turn-off --arg <ids>` turns off what the person unticked. Nothing there turns
a switch on. After such a link the phone shows which computer it was, with **Unlink**.

### Updating the phone's app

`setup/phone-app {peer}` says which version a linked phone has (`system/about` →
`app.version`), and `setup/update {peer}` installs the computer's, downloaded as for setup, wherever the
phone is (`Setup::update`):

1. The app gets the APK over the link, on the stream
   `update/install {size}`. It checks it (`PackageManager.getPackageArchiveInfo`):
   Orither, signed with the very key of the installed app, and no older, and answers
   `{"checked": true}`. Then it hands it to the engine (`install {size}` and the
   bytes), which writes it to `/data/local/tmp/orither/update.apk` and runs `pm
   install -r`, as `adb install` does. Android checks the key again and refuses an
   older version by itself. Installing ends the app, and with it the stream; a
   failure comes back as a second line. The engine then starts the new version's
   engine with its own secret, which ends it (`restartFromUpdate`, the app's launch
   command with the new APK), so the update needs nothing from the computer after.
   Where the engine does not run, the answer has `"helper": false`, and the computer
   goes on to adb.
2. Otherwise adb: over USB when this phone is on the cable (`helper::on_usb`, the
   same check of the install as for starting the helper), or through the link with
   wireless debugging opened for the moment when the phone allows **After
   restarts** (`helper::through_wireless`, as below). Without a cable the
   install's answer often goes with the app it ended.
3. The update counts once the phone is back with the new version, within four
   minutes; then `helper::ensure_engine` replaces an engine that adb's install left
   running the old code.

The UI shows it in **Settings › Phones**, and hears `setup/updating {peer, step, percent?}`
(`download`, `send` with how much is there, `install`, `restart`), then `setup/updated {peer, version}` or
`setup/update-failed {peer, error}`. A linked computer could already do far more
than install Orither; installing only ever replaces Orither, with Orither.

A few seconds after each phone connects, the computer asks for its version again and tells
the UI (`setup/phone-app {peer, ...}`, as the call answers), so that **Settings › Phones**
is right after an update by any other way. When the phone's app is older, the computer updates
it by itself (`setup/unasked.rs`), unless "Download updates by itself" is off:

- Only where the phone asks nothing: its helper runs, or its cable is in. Wireless debugging
  could ask a question that nobody expects.
- Only where it costs nothing and is quick: on its cable, on the same network, or straight over
  the internet when the phone says that its network is free (`app.metered`).
  Never over Bluetooth or through a relay: the public one lets about 50 KB/s through, which makes
  that twenty minutes and more. Pressing Update works there too.
- Only while nothing of the phone is in use here, nor at another computer (below): every feature answers `Feature::in_use` (a call,
  the phone's screen, the computer's screens, the second screen, a setup at work, Android's question
  about the Wi-Fi), and `Session::is_busy` sees a file, the microphone and the camera as traffic.
  As the phone installs once it has the whole app, the last byte waits until that holds again.
  After ten minutes of waiting a notification says so, once for each version, as what never ends
  (a call that a phone's older app wrongly reports, for one) would keep the update away for ever.
- One that failed is not tried again for a day or until the next cable, nor one that a leaving
  phone cut short three times (`phone-updates-tried` in the settings, by phone).

**With several computers** one updates the phone's app at a time, and none while another has a call,
a screen, an app's window, a file or sound of it, also where somebody pressed Update: installing ends
the app, and with it all of that. Being connected is no use. Only each computer knows what it has
open, so the phone asks the others: a computer calls `update/free` before it begins and before it
sends the last byte, and the phone then calls `setup/in-use` on every other one
(`feature/update/OneAtATime.kt`), which answers with the two questions above. One that does not
answer within six seconds counts as busy. A second `update/install` meanwhile is answered with
`"later": true`. By itself a computer looks again every ten seconds, and after Update was pressed it
says "Another computer is busy with the phone, and the update would end that." So of two computers
with different versions the newer one updates the phone, and the older one only says that it is
behind: the phone refuses an older app whoever sends it, and so does Android.

After it a quiet notification says "Orither on <phone> was updated." Where it may not or did not
work, Orither shows a notification of its own, "Update Orither on <phone>", with the reason,
once for each version of Orither on the computer (`phone-updates-told` in its settings, by
phone), as phones connect again and again. An app newer than the computer's always stays: then the
notification is "Update Orither on this computer" and leads to its updates.
The click on it shows the window on **Settings**, where the phone's **Update** button is:
an own notification whose app is `orither:<page>` (`notifications::opens`) makes the UI open
that page (`nav/open {page}`). It goes once the phone is updated.

On the phone the update ends the app. If a window of it was open, it comes back by itself where
the accessibility service lets the app open one, within ten seconds and while the phone is
unlocked; otherwise a quiet notice says "Orither was updated" (`feature/update/AfterUpdate.kt`).
Android tells the new version how the old one ended (`getHistoricalProcessExitReasons`, from
Android 11), with a note the old one left on whether a window was open.

### After a phone restart

The link comes back by itself after a restart, but the engine does not, and only
adb can start it. On a phone with a PIN nothing of Orither runs before the first unlock.
So once the app holds `WRITE_SECURE_SETTINGS`, which setup over the cable
grants, the computer brings its own adb through the link
(`features/helper.rs` and `feature/helper/Helper.kt`):

1. The computer calls `helper/open`. With Developer options off the phone refuses
   (`developer`): that is the person's way to keep debugging off. Otherwise it turns
   USB debugging on if it is off, since adbd started only for Wireless debugging stops
   again when Orither turns that off, taking the new engine with it. Then it sets
   `adb_wifi_enabled` to 1, noting, if it was off, that this is Orither's doing. On a
   network the user has not trusted, Android turns it straight back off and asks
   them (17 leaves it on, see below). The phone tells the computer (`asking`) and waits a
   minute. A loud notice says so too, unless the person tapped on the phone to be asked, and
   goes once they answer; a no is seen only while the helper runs.
2. The phone finds adbd's TLS port through NSD (`_adb-tls-connect._tcp`), keeps the
   announcements from its own addresses that answer on loopback, and replies
   `{state: "ready", port}`.
3. The computer listens on `127.0.0.1:<any>` and carries each connection there over
   a `helper/connect {port}` stream, which the phone joins to `127.0.0.1:<port>`.
4. The computer runs `adb connect` to that address, asks for its turn (`helper/turn`), then runs
   the launch command and `adb disconnect`, and sends `helper/close`. The phone puts the setting
   back once no other computer has Wireless debugging open.

A start replaces the engine that runs, and after a restart of the phone every computer finds none
at the same moment. So the phone gives one of them the turn at a time (`Turn.kt`), the phone's own
adb included, and a computer with a cable asks as well. The others wait, and hear `start: false`
as soon as the engine answers. If it does not within 20 seconds, as when the first computer left in
the middle, the next one goes.

This uses the computer's own adb key, which the phone already trusts from USB, so
there is no pairing code and no key to copy. adbd sees a connection from the phone
itself, so this works over every route, the relay included.

Wireless debugging stays on only for those seconds. The phone also turns it back
off after 2 minutes, and when the computer that opened it disconnects; another
computer's `close` does not end it.

**Orither only undoes its own change, and always does** (`WirelessDebugging.kt`, which
knows no Android, so `WirelessDebuggingTest` tries every way out). Before it turns the
setting on it writes down that it does, with the number of the phone's start:

- **The app is killed, or the phone restarts, while it is on**: at its next start the app
  turns it off, however long that took.
- **Nobody answers Android's question**: it is off already, but an answer in the next hour
  turns it on. The phone then uses it (`helper/retry` to the computers) and turns it off
  30 seconds later if nobody does. A question goes with a restart of the phone.
- **"Ask again" while the first question is still there**: Android puts the new one on top
  and may leave the other (seen on Android 13, not on 16). So the app counts its questions, and
  after the new one is answered and used it goes on watching for an answer to the old one,
  for an hour, unless the engine sees that none is on the screen. In that hour the first
  turning on by anyone counts as that answer, and goes off after 30 seconds.
- **The person turns it on in Settings meanwhile**, for another computer: on a Wi-Fi that is
  not allowed, Android then turns it off and asks anew, which an answer to the old question
  does not do. That one is theirs and stays. For the first 6 minutes it counts as Orither's,
  whose notice says to do just that.
- **Anyone else changes it** while Orither has it open: it is theirs from then on. What the
  person had on before is never noted, so never turned off.
- **It was on already when the person sets the phone up, but not for good here**: Android asks only
  as it is turned on, so Orither turns it off and on. After a yes it stays on, as it was. After a
  no it is off, and after no answer too, once the question is gone. Orither does not turn it back on
  for them.

Android writes the setting to 1 once more as adbd gets its port, seconds after it was
turned on or allowed. So the phone takes "it is on" for true only once adbd has its port,
and looks for 3 seconds after turning it off whether it came back. Android itself turns
Wireless debugging off when the phone leaves that Wi-Fi network.

**Android 17 is different** (`WirelessSetting.staysOn`; read in AOSP's `AdbDebuggingManager` and
seen on the 37.2 emulator). `adb_wifi_enabled` only says that Wireless debugging is wanted: Android
opens and closes adbd's port as the phone joins and leaves networks, and leaves the setting on while
it asks, after a no, off Wi-Fi and with Developer options off.

- That it is allowed shows only in adbd's port, and that Android asks only to the engine. Without the
  engine, no port in 15 seconds counts as a question, and only a port within 2 seconds as "for good",
  since nobody answers that fast.
- Android asks only when the setting goes from 0 to 1. Where it is on and closed, Orither turns it off
  and on.
- A yes opens the port even if the setting was turned off meanwhile, and then nothing says so. So the
  setting stays on for as long as the question may be there, an hour at most, and goes off with it.
- Later versions tell an app 0 until the setting changes while the app runs (`HiddenSwitch`). Before
  that the engine says what it is, or else an open port, and Orither writes 0 before 1.
- It trusts a network by its access point's address or by its name. `dumpsys adb` ends with what
  Wireless debugging is open on (`adb_wifi`), which is no list of what is trusted, and its
  `is_trusted_network` is false wherever it is not open. So `Debugging.allows` reads only the keystore.

Turning it on, starting the engine and turning it off again works on 17 as before: the engine came
back within 4 seconds of the link on a restarted emulator, and went on with Wireless debugging off.

**Android forgets a computer 7 days after its last USB use** (`adb_allowed_connection_time`).
Connections over Wi-Fi do not count: AOSP stamps a key's last use only for USB, so the
4-day "quiet run" Orither used to do through Wireless debugging kept nothing alive, and
is gone. Instead, once the app may write secure settings, it turns the limit off
(`feature/helper/KeyLimit.kt`), after telling the person once: a notification, "Your
computers stay allowed", or, if they get no notifications from Orither, the same words
on its screen, which stay there with **Keep the 7-day limit**. That puts the limit back
as it was, and so does unlinking the last computer. Uninstalling Orither without that
leaves the limit off. Orither turns the limit off again after Developer options were turned off
and on, which resets it; if the person puts it back in Developer options themselves,
Orither leaves it. The computer still records when it last reached each phone by cable
(`helper-contact`), to tell an expired key from a revoked one.

**One question, then none until the person acts.** The phone turns the setting on by itself
only on a network that was allowed before, as far as it knows. Only the running engine can
hear of "Revoke USB debugging authorizations", so after that Android may ask once with nobody
expecting it. That is the last time there: the phone writes down that this network asks, on
disk before it goes on, and no computer's try and no restart brings the question back. A
person does: with a tap on the phone's notice, on its Home or in its guide, or with "Ask again" at the
computer (`helper/open {asked: true}`). Each of these is good for one question within 5
minutes, or a second computer would have Android ask again right after a no. `{quiet: true}`
is for the phone's own start: it does not wait for an answer.

Android trusts networks by BSSID, which apps cannot read, so the phone tells them apart by a
hash of the IPv4 gateways, interface, domains and DHCP server (`Networks.kt`; the IPv6
gateway comes a moment later, and gave one network two names). With the engine running, the
app reads Android's own list of allowed networks instead of guessing. A home with several
access points is one network to Orither and several to Android, which may ask about each: a
question at one of them holds Orither back at all, until the engine runs at an allowed one.

**Asking while the person holds the phone.** `helper/network {ask: true}` opens Wireless
debugging once, so that Android asks about the network of now, and answers what came of it
(`allowed`, `once`, `refused`, `unanswered`, or why it could not ask). Setup over the cable
ends with it. On a network where the helper cannot start, the phone posts one quiet notice,
once for each network, whose tap asks. It waits 30 seconds first, because right after a restart a
Wi-Fi goes by another name until all of it is known, and it goes once the helper runs
(`WifiQuestion`); and when the phone joins an allowed Wi-Fi it sends
`helper/retry`, so a phone restarted on mobile data gets its helper back at home. As long as the
helper does not run there, Home says that not everything works, and offers the same tap. A yes
without the tick lasts until the restart, so the notice comes once more after it; after a no, no
answer, or a notice swiped away it stays quiet for that Wi-Fi, and Home is the way.

**Rehearsal.** For Android to ask while the user is holding the phone, rather than
after a restart, setup ends with `helper/network {ask: true}` (above). Opening Orither is no
reason to ask: Android's question closing brings Orither back to the front, so a no would bring
the question straight back.

Android's question can vanish before anyone sees it. At the end of USB setup on a
POCO F7, it appeared just as a tap landed on Orither's screen under it; Android gave
that tap to Orither, moved Orither's task to the front, and the question went behind
it and closed, while the computer said "Check your phone". So
while Android asks it posts a notice of its own that opens Wireless debugging in
Developer options, where turning it on asks again. The notice goes once the person
allows, or after the late answer stops counting. The computer's "Check your phone"
offers **Ask again** (`helper/rehearse`). With the helper running it is `helper/network {ask:
true}`; without, the same question starts the helper, for which a yes without the tick is enough,
and the helper then sees whether it was ticked. Only a yes for good is told as "Restarts are
covered". Every other answer says what happens after a restart and what helps. Where the helper did
fail to start because of the network, the same button on that notice is `helper/start
{phone}`: the supervisor tries again, which asks too, and says once more what came of it.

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

**Setting it up**, from the Settings page's **Start without a computer** row:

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
A separate process keeps a decoder crash or GPU trouble out of the main app. What it
says on standard error goes into the log. A window that goes without being closed here says why, as
when this computer cannot draw one at all, or the capture was stopped on the phone: in the UI
(`screen/gone`), or in a notification while Orither's window is not on the screen (`Screen::say_why`).

A window outlives the link it was opened on. When the link ends, as with a cable pulled out or a
break in the network, the window dims its last picture and says "Reconnecting…" in its title,
and the computer asks for a new capture once the phone is back (`Showing::converse`). A link only
ends after half a minute without a word, so the window says it as soon as nothing comes for 2
seconds and a ping goes unanswered for 2 more (`Session::falls_silent`); if the phone is back
before the link ends, the capture simply goes on. Marks between the packets tell the viewer of it
(`lost`, `here` and `back` in `orither_viewer`'s `stream.rs`).
An app is opened again on the new display. After 30 seconds without the phone the window closes,
which is said once for all the windows of that phone. A capture that ends while its link holds was
ended by somebody, here or on the phone, and is not asked for again.

A window opens whole on its screen (`place.rs` in `orither-viewer`): a mirrored phone at 85% of the
screen's height in the phone's shape, an app at 1100×720, both smaller where there is less room.
Windows cascades new windows without a look at their size, so there the window stays hidden until it
is moved clear of the taskbar and the screen's edges. A Wayland window learns neither, so on Linux
only its size is cut to the smallest screen, and the desktop places it. An app opened again, or one
of its notifications clicked, brings its window to the front on Windows (`screen/front.rs`).

### The screen without the engine

A phone without the engine shows its screen with the app's own means (`feature/capture`
and `feature/control`), and the computer cannot tell the difference: the same calls, the
same scrcpy video and control messages, the same pacing. `screen/start` picks by what
`access` says, and such a session's name starts with `app-`.

- **The picture.** Android's `MediaProjection` draws the screen on `MediaCodec`
  (`ScreenCapture`, `Encoder`). The person allows it on the phone, and since Android 14
  one "yes" is good for one virtual display. So that display is kept while a computer is
  connected (`Projections`), each new window only gives it something else to draw on, and
  the question comes once. The computer hears `screen/asking`, then `screen/allowed` or
  `screen/refused`. Closing the window takes the question off the phone. With the
  accessibility service on, it comes forward by itself, and a locked phone lights up and
  asks to be unlocked first; without it, it waits in a notification.
- **`PROJECT_MEDIA`**, which adb can grant once, answers the question by itself, locked or
  not, and then Android does not take the screen back at the lock either, which it
  otherwise does from Android 15 QPR1 on. The screen is then given back after each window, and
  one that opens meanwhile waits until it is (`Projections.giveBack`).
- **Touch and buttons** go through the accessibility service. Android takes a gesture
  whole, so a finger on its way becomes many pieces of 8 ms, each going on where the last
  ended, with one on its way at a time and the moves meanwhile merged (`Fingers`, which is
  tested without Android). The wheel becomes a finger that drags (`Wheel`).
- **Typing**, on Android 13 and later, uses the service's own input method, beside the
  keyboard and with no way to read the field; before that it replaces the focused field's
  text (`FieldTyping`, `Edit`).
- **What falls short**, as `access` lists it: `asks-each-time`, `stops-at-lock`, and
  `passwords-hidden` (from Android 15 on, Android blacks out an app that shows a password
  field, and the text of notifications in the shade). An app cannot have a window of its
  own this way.

On the Android 16 emulator, a moving picture at 360x800 came with 60 pictures a second,
12 to 15 ms behind the phone's clock, the engine's and the app's alike.

### Everything else without the engine

Android drops what an app starts from the background, with no error, unless the app is on
the screen or its accessibility service runs (`mayComeForward`). `openOnPhone` asks the
engine first, then Android where it may, and is the one way to open things on the phone.

| Thing | How the app does it alone | What falls short |
| --- | --- | --- |
| Opening apps, notifications, app calls | with the accessibility service, or Orither on screen | on the phone's own screen only |
| Microphone | `AudioRecord`, as raw 48 kHz stereo (`Microphone`) | |
| Camera | Camera2 onto the same `Encoder` as the screen, the phone's first camera (`Camera`) | |
| Texts | from the SMS app's notifications (`sms/Arrived.kt`) | `new-only`: those since the app started, kept in memory; `codes-hidden` |
| Clipboard, phone to computer | a tap: the Quick Settings tile, the link's notice, the share sheet, or Orither's Send page | `by-tap` |
| An app in its own window, sending the app in use to the computer | not at all | |

- **Photos** need no engine, but since Android 14 a person can choose single ones where Android
  asks. The phone then says `some-only`, and its own page offers to allow all of them.
- **The microphone and the camera** need a foreground service of their type
  (`HardwareService`), which since Android 11 starts from the background only while the
  accessibility service runs. They go on if that service is switched off meanwhile.
  How captures end is [below](#nothing-captures-for-nobody).
- **A text is answered through its own notification** (`sms/reply {thread, address, text}`),
  with the engine too: the app fills in the notification's reply field, as a watch does, and
  the SMS app sends it. So it works only while that notification is there, or after it was read
  on a computer, which each thread says (`reply`). Writing to somebody new needs the phone. The computer passes the
  thread and address on as they came, never sends twice, and tells its UI one of three things
  (`features/texts.rs`): sent, refused in the phone's words, or not known, where the link went
  before the answer. What was typed stays until it was sent.
- **An answer never guesses whose conversation it is**, because a text to the wrong person
  cannot be taken back (`Arrived.target`). A conversation goes by its shortcut or by the
  number of the one person in it; a group is never one of its members. Where there is only a
  title, the notification's key belongs to its id, and one that does not go on from the
  lines known counts as another conversation. The phone refuses, in words, when two
  conversations shown now have the name asked for, when the computer's `thread` is not the
  one the notification is about now, and when only a title is known and no `thread` came.
  It reads the notification anew just before it answers.
- **Reading a text on a computer takes its notification away, and answering comes after reading.**
  So the app keeps what that notification answered with (`sms/Kept.kt`), in memory, for the
  conversation that it was certain to be then. An SMS app may use the same `PendingIntent` for its
  next notification, which then leads to another person: every notification takes its own out of what
  is kept, and while Orither sees no notifications nothing is.
- **A saved contact's text comes without a number.** The notification has their name and,
  from Google Messages, a link to the contact (`Person.uri`); its shortcut is that app's own
  number for the conversation, not Android's. So with the engine the text itself says which
  stored conversation it is (`storedAs`): the newest incoming text there has the same words
  within 10 seconds, its number is that contact's, and no other conversation is like that.
  It is proved again from both sides just before sending. Two contacts of one name are never
  told apart, a group never counts, and then the thread says `why: "number"`. Without the
  engine a contact's only number shows, but the answer still goes by the id the phone gave.
- **A text read or put away anywhere is unread nowhere.** Android's store calls a text unread
  until the SMS app has shown it, and takes no word on that from another app or the shell. So the
  phone's app keeps, for each conversation, up to when it was seen (`sms/Seen.kt`), and `threads`
  counts only what came later. It is seen once a computer has it in front of the person
  (`sms/read {thread, until}`) and once its notification is swiped away or dismissed, on the
  phone or a computer. With `read` the app also presses "Mark as read" on the notification, as a
  watch does, which is the one way to tell the SMS app, and takes it off the phone. That can send
  a read receipt (RCS), so the window says `read` only while it is focused and shows the
  conversation, and putting a notification away never presses it. What is read
  in the SMS app itself shows by its notification going, or at the engine's next look, twice a
  minute. Every computer hears `changed`. The window counts a conversation as read at once, and
  keeps that (`features/chats/read.ts`) to tell a phone that was away.
- **The clipboard** can be read only by the app with the focus, so the tile and the notice
  open an empty window for a moment (`SendClipboardActivity`). A computer that does not
  share its clipboard would drop the text without a word, so the phone says that instead:
  computers that share have sent `follow`. It also says so where the person turned the clipboard off.

### Stop, for the microphone and the camera

While a computer uses the phone's microphone or camera, a notice on the phone names it,
whether the engine lends them or the app itself (`feature/hardware/HardwareNotice.kt`).
Android's green dot names no computer, and before Android 12 there is none. The notice follows
the list of captures (below): it is asked for before the camera opens and stays until it is
closed, whether anybody takes the pictures or not. Android takes a moment to show it, up to half a
second on a busy emulator. "Happening now" on Home follows the streams. The same notice names a
computer that sees the phone's own screen; its Stop only ends that, and the computer may ask again.
An app's window has none, and where the app itself captures the screen, `CaptureService` has the notice.

**Stop**, on the notice or on Home, ends it, and it stays ended (`HardwareStops`): a program
on the computer may ask again a second later. It is kept for each computer and each of the
two, on disk, since a restart of the phone is no yes. Until it is lifted, `screen/start`
fails for them in words. The person lifts it with **Allow again** on the notice that takes
the first one's place, by turning the thing off and on in Orither's settings, by unlinking
the computer, or at the computer, whose switch calls `hardware/again {what}`.

### Nothing captures for nobody

A camera or a microphone that runs on because something went wrong is the worst fault this
feature can have. Up to 0.6.5 it could: a capture was known only once it ran, so one that was
still starting when its computer connected anew, or turned the device off, belonged to nobody and
ran until that computer went away for good. Now `Captures` keeps one list for the engine's
captures and the app's own, of the screen, the microphone and the camera alike, and each is in it
from before it starts until all of it is gone. It ends with whichever of these comes first:

- **The connection it was asked for on ends or is replaced** (`link/Connection.kt`), also while it
  still starts. A computer that connects anew, as when its cable is plugged in, asks again. The
  link tells of a new connection only once the old one is closed, and passes on no call and no
  stream of the old one after that (`Node::admit`), so none is taken for the new one's.
- **Another one takes its place**: for the camera any other, for the microphone another of the same
  computer, for the screen as the app shows it any other. That one starts once this one is gone.
- **Nobody opens it** within 4 seconds of its start, or its stream has ended.
- **Nobody takes it**, for the camera and the microphone: nothing of it was confirmed for
  5 seconds (`untaken.rs`), as when the computer sleeps, hangs or has lost its network. The link itself
  notices that only after 30. The stream ends with a code of its own, so that a computer that
  comes back in time asks anew by itself and does not take it for a Stop on the phone. A window
  with the screen or an app in it is not ended by this: it waits for the link, and asks anew once
  that has ended.
- **The app dies**: the engine holds scrcpy only while the app holds the socket.

On the computer, a start that is given up while its answer is on the way goes on by itself, and
stops what it got (`Capture::begin`).

### What the phone says of a Stop

A stream that ends says nothing of why, so the phone tells the computer
`hardware/stopped {what, session}`: just before it ends the session, for each refused start
and after each connect (then `session` is null, as when none ran at that moment). `hardware/resumed {what}` says that it may
again. A lost link, a thing turned off and the computer's own `screen/stop` send neither.

### When another computer takes it

The microphone and the phone's screen go to as many computers as ask. The camera, an app and the
screen that the app itself films are in one place at a time, and the newest computer to ask gets
them: whoever asks is the one sitting there. The computer that had it hears so before it ends, as
`hardware/taken {what, session}` for the camera and `screen/taken {session}` for a window. Neither
says which computer has it now: the names of linked computers stay on the phone.

- **The camera** turns off there as with a Stop, except that the phone keeps no Stop: its row says
  that another computer uses it, and turning it on takes it back.
- **An app** leaves the first computer's window when a second one opens it, as Android has an app on
  one display. The first would show its last picture for good, so the computer says with
  `screen/start` which `app` its window is for. Once the engine finds the app on the new window's
  display (`shows {session, package}`), the phone ends the old window, and not before: a display
  that ends takes along the app that is still on it. The first computer says "WhatsApp is on another
  computer", with a button that opens it there again.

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

Pacing keeps the picture live, but a link that stays slower than the encoder still gets bursts
of pictures after key frames. Upstream scrcpy cannot change its bit rate while it runs, and
restarting a capture would close an Integrated Mode app's display. So the Android app carries
scrcpy's server with a small change (`android/scrcpy/bit-rate.patch`, built by
`android/scrcpy/build.sh` from the pinned release): control message 100, followed by a
big-endian u32, sets the running encoder's bit rate (`MediaCodec.PARAMETER_KEY_VIDEO_BITRATE`),
and an encoder started again after a reset or resize keeps it. The server keeps scrcpy's version
name, since an engine that is still running from the app before an update checks it. A second
change, `app-display.patch`, is for the displays of apps. One part, for a phone's density, is told under
Integrated Mode. The other is for a window larger than its app's display may be, as on a wide
screen: upstream cuts each side to the limit, which leaves
the window's sides empty. Here the display keeps the window's shape, and a density as much lower
as it is smaller, so that the app is as large in the window as before. A phone's encoder may
refuse a size only once it is asked for it, as when a window is maximised: the display then
shrinks with the video, or clicks would land beside what they point at. A size that is only
rounded to what the encoder takes keeps its density, because Android starts an app's screen anew
for another one. An app's display may be 3440 pixels long, except over a relay and Bluetooth.

The computer hands the window the route's bit rate as the top, and the window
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
a taskbar button of its own (`screen/shortcut.rs`). The window waits at most 2 seconds for an icon
it has not fetched before, and opens without it.

A window that follows its size opens before the capture starts. Its first messages
are its screen's scale, which only the computer hears, and its size, which becomes the
display's size from the start, so that an app adapts to the computer once rather than
again a moment later. The display's density is 200 dpi times that scale, so an app reads
as large on a scaled screen as the computer's own programs. That size, and anything else
for the control channel, waits for the codec id on the video channel. scrcpy starts
taking control messages before its encoder exists, and a resize in that moment kills
the capture.

Android gives an app its window's density nearly everywhere, but not from the display of its
application (`WindowManager.getDefaultDisplay()`) or `DisplayMetrics.DENSITY_DEVICE_STABLE`:
there it stays that of the phone's own screen. An app that takes sizes from both is drawn at two
scales, as Instagram seems to be, and `tools/testbed/scale-app` shows it for every such value. For these
apps, listed by name in `screen.rs` (`SIZED_BY_THE_PHONE`), the server is told
`phone_density=true`: the display has the density of the phone's own screen and as many more
pixels, and the phone's graphics chip scales it down for the video, whose size stays the
window's (`DisplayLayout` in the patch). The app is as large as at 200 dpi, only at one scale.
It costs the phone the pixels: a window of 1100x720 on a phone of 519 dpi takes a display of
2854x1868. So the others go without, and there is a limit of 4096 pixels a side and 8.3 million
in all, as on a 4K screen. Beyond it the app is drawn larger, still at one scale: on that phone
1.4 times for 1720x1400, 2.1 times for 3376x1400. An older Orither on the phone ignores the
option.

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

## Files from the phone

`features/transfer.rs` takes every file that comes from the phone: a download, a file
opened from the gallery or the file list, and a copied file. Its name is the phone's to
choose, so it loses any folders, control characters and marks that turn the direction of
text, and on Windows also `< > : " | ? *`, trailing dots and spaces and device names such
as `NUL` (a colon would write into a hidden stream of another file). It arrives under a
name of its own ending in `.part`, and takes its real name only when whole, never over a
file or another transfer's name. The phone breaks the stream off, with a reset, when it cannot
read on (`Duplex::give_whole`), and fewer bytes than it announced are refused, as some of what it
reads comes through a pipe, whose end says nothing. A size that no app knows is left out. On Windows it carries the mark a browser gives a
download, so SmartScreen and Office's read-only view apply. Opening a program, script or
installer does not run it: it is saved in Downloads, and a question offers to show it in
its folder or to run it. A file that Orither's own WhatsApp client saves goes the same way
(`save_copy`), and WhatsApp Web's downloads get their names by it (`free_name`).

What other programs read from Orither's cache (`opened`, `clipboard`, `dragged`) stays there for a
day and up to 2 GB, and is cleared as Orither starts and before the next comes (`kept.rs`). A program
that still has such a file open keeps it on Linux, and on Windows keeps it from being deleted. What
was opened and then changed here is nowhere else, so it stays: each file has a folder named after the
moment it came, and is dated to that moment, so that a later date tells of a change. One beside which
an editor put a file of its own, as they do for what is open, stays too.

What the computer sends goes to `files/write` or `clipboard/put` with its `size`. A phone
whose `system/about` has `files.answers` says on the stream what became of it, `{saved}` or
`{error}`; an older one ends the stream, whether it saved the file or not.

Either side can cancel files that are on their way, and one Cancel ends all that were sent
together (`UnderWay`). A file that the computer sends ends with a reset of its stream, as a
plain end would look like a whole file. One that the phone sends is answered
`{error, cancelled: true}`, and so is every later one of its batch, since a phone up to 0.6.5
goes on with the next. The phone cancels by ending the stream early, while the connection
stands. A file that had arrived by then stays, and one that had not leaves nothing.

`transfer/save` fetches any number of files as one transfer, into Downloads or a folder the
person picked, and `transfer/upload` takes folders too: it makes them on the phone
(`files/make`) and sends what is in them, following no link to a folder.

## Looking at the phone's files

Photos and Files share three things in the window:

- **The list** (`features/collection`) puts only what is near the view into the page, so ten
  thousand scroll like ten. `layout.ts` says where each is, and `selection.ts` what a click, a
  lasso or a key makes of the selection; both are plain functions with tests.
- **The viewer** (`features/viewer`) opens with the small picture that is there already, and the
  file itself takes its place. A HEIC or raw picture comes as a JPEG that the phone makes
  (`picture`); PDFs are drawn by pdf.js, a page at a time. `vite.config.ts` says which of its files
  come along, and NOTICE whose they are. Its Liberation fonts stay out, for their own licence
  agreement: the computer's font stands in for Helvetica.
- **Dragging** (`features/drag`), below.

**Deleting asks once on the computer.** What Android lets Orither do to files goes for photos too, so
they are gone at once where Files is on. Where only Photos is on, Android asks the person itself on the
phone (`AskDeleteActivity`), and the computer says so and takes them off its page once they are deleted.

**Nothing is downloaded to be looked at.** `gallery/original` and `files/read` take `from` and
`count`, so the phone sends the part that is asked for (`afar.rs`). WebView2 asks for ranges
through `orither://`. WebKitGTK plays from the loopback server that WhatsApp's sounds use
(`playing.rs`), and it reads on as fast as data comes and keeps all of it in `/var/tmp`. So the
page says how far it needs the file (`viewer/reach`, 45 seconds ahead), and the server
sends no further. A phone that is gone is asked for the rest until it is back, so a short break
goes unseen: the player has what comes next. When it has played that, it says nothing, so the page
notices that the picture stands still, says so if the phone is away, and otherwise asks anew from the
same place. A phone
with an older Orither sends no parts, and the viewer says that it needs an update.

**Dragging out.** Other programs take files that lie on this computer, and the desktop only takes a
drag over while the button is held. So the page follows the pointer (`carry.ts`) while
`drag/fetch` brings the files into the cache's `dragged` folder, and `drag/out` then has the
desktop go on with the same drag: GTK on Linux, on X11 and Wayland (`drag/linux.rs`), and the
shell on Windows (`drag/windows.rs`). Large files in Files are fetched only once the pointer
leaves the window, as they may just be on their way to another folder. What would take longer than
12 seconds is offered a folder instead. What was dragged stays for a while (above), as a chat
may read it only when it sends. Two traps, both seen with WebKitGTK:

- A change of the page's text selection during the drag empties it on Wayland, so nothing in the
  page can be selected meanwhile.
- The page never sees the button go up, and would miss the next press. `let_go` tells it.

On Windows the shell's drag returns only when it is over, and Tauri's event loop keeps everything back
while one of its handlers runs. So a timer begins it, outside the handler. Else the page hears nothing
meanwhile, neither what the pointer is over nor that somebody calls.
Windows also begins only with the pointer's next move, and whoever waits for a file holds it still. So
Orither moves the pointer to where it is, from another thread: until then Windows' loop calls no timer. The loop does not hear Escape either, as
WebView2 has the keyboard. The page does, and `stop` hands it on.

Virtual files, which are fetched as they are dropped, were left out: Linux has no way for them that
file managers and chats share.

**Dragging in** is one listener for the window (`drag/index.tsx`). An element with `data-drop` is
a place, by its folder on the phone: a folder in the list, a step of the path, the folder
shown, or Photos, which is the album `Pictures/Orither` for pictures, videos and folders, and Download for
the rest, which Photos would never show. Anywhere else is Download on the phone,
except on WhatsApp's page, which takes files for the chat. What came from here and is let go of
over the window again is moved on the phone (`files/move`), never sent back.

## Clipboard

The engine watches the phone's clipboard through a `ShellContext`, and the app writes
it. Without the engine, what is copied on the phone goes by a tap (above). The phone only reports changes while the computer asks (`follow {on}`), which it does again whenever `access/changed` comes.
What is copied on the phone goes to every computer that asks, once to each (`Copies.kt`), which may then
read the files of its last few copies and no others, as the engine could read any. What a
computer copies goes to the phone in focus and no further: another computer never gets it, and nor
does another phone, also while the one in focus is away. What any linked phone copies comes to the
computer, which reads its files from that phone. A computer the
person keeps the clipboard from (`Switches.shareClipboard`) neither gets nor sets it. Files go
from the computer into `Download/Orither`, and reach the clipboard as a `FileProvider`
URI. A guard on each side stops a clip from echoing back. The computer looks at its
own clipboard twice a second, but only while sharing is on and the phone in focus is connected;
otherwise it leaves the clipboard alone. Copied files go across at once, pasted or not, so more than
256 MB stays where it is, either way, and the computer says so and how to send it. On Windows it reads it only when the clipboard's
sequence number has changed, so it does not hold it against other programs or make them
render what they offer. A copy that asks not to be recorded, as password managers' do
(`ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`,
`CanIncludeInClipboardHistory` or `CanUploadToCloudClipboard` of zero on Windows,
`x-kde-passwordManagerHint` on Linux), is neither sent to the phone nor kept in the history.
What Android marks as sensitive (`ClipDescription.EXTRA_IS_SENSITIVE`) still comes, with `sensitive: true`,
as pasting a password is what somebody copied it for. The computer then puts it on its clipboard with
a mark of that kind, so that no clipboard manager keeps it, and shows it nowhere: not in the history, so
not to AI tools either, nor as a file on its way, nor in the log.
A picture copied on the phone goes on Windows' clipboard as PNG and as a bitmap beside the
file, so it pastes into Paint and Word too.

## Hardware

`hardware.rs` keeps which devices are wanted and `hardware/linux.rs` or
`hardware/windows.rs` runs them. What both share is the phone's side: `capture.rs` has its
engine capture, `filming.rs` decodes its camera, `turned.rs` turns the pictures the right way
up, and `picture.rs` fits them.
`devices` answers `how` for each, which is what the device is on this computer. When the
phone stops its microphone or camera by itself, the device turns off here too and says so,
and stays off until it is turned on again: a program may still ask for it.

A Stop tapped on the phone, for its microphone or camera, is kept there, over restarts of both
sides (`stops.rs`). The phone says `hardware/stopped {what, session}`, and again with no
`session` each time it connects or refuses `screen/start`. Turning the device on here calls
`hardware/again {what}`, once the phone is there to hear it. `hardware/resumed {what}` says
that somebody allowed it on the phone. In `devices`, `stopped` tells such a device from one
that was turned off here.

### The right way up

A camera's sensor lies across the phone, so its pictures lie on their side while the phone
stands upright. Neither scrcpy nor the app turns them: turning the encoder's picture would
restart it. So the phone says how far to turn, and the computer turns each decoded picture,
whoever captured it.

- **The phone** answers the stream `hardware/turns {session}` with a byte, the quarters
  clockwise, at once and each time it changes (`feature/hardware/Turning.kt`). It adds up
  Android's `SENSOR_ORIENTATION` of the first camera, which both ways of capturing take, and
  how the phone is held; a camera on the front counts the other way round. The phone's
  accelerometer says how it is held, so that Android's rotation lock makes no difference, and
  is read only while that computer films. Another way counts once the phone is more than 60
  degrees off the last one, so that nothing turns back and forth near 45. Lying flat, the last
  way stays, and until there is one, the way the screen is drawn.
- **The computer** opens that stream before it takes the video, so the first picture comes the
  right way up. A picture on its way as the phone is turned still gets the new turn, which
  shows for a picture or two. An older phone ends the stream without a word, and its pictures
  stay as they come; an older computer never asks.
- **The webcam keeps its size**, since most programs cannot follow another. A picture that
  stands is made smaller until all of it is in, with black at its sides. Each row is mixed from
  those around its place, so that thin lines stay whole. A picture that lies fills the webcam
  as before, cut or edged with black where the shapes differ.

At 1280x720 in a release build (Core i7-12700K), turning by a quarter and fitting takes 0.7 ms
a picture, or 0.8 to 1 ms at the pace of a camera, when the processor rests in between.
Without a turn it is 0.3 to 0.4 ms. Decoding the picture takes 2 ms and more.

### On Linux

`pactl` creates a `module-pipe-sink` and a `module-pipe-source` with FIFOs
in `$XDG_RUNTIME_DIR/orither/`, as s16le 48 kHz stereo. Both set `node.virtual=false`,
because KDE's sound panel hides virtual devices, and a low `priority.session` so they
never become the default on their own. Orither removes them as it quits, on SIGTERM
too, and removes any a crash left behind when it starts.

- **Speaker:** whatever reaches the sink goes to the phone over the stream
  `speaker.play`.
- **Microphone:** the engine's scrcpy audio capture, or the app's own, goes into the source, but only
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
  device opens again at the phone's size: that of its pictures as they come, however the
  phone is held.
- **Camera in PipeWire** (`hardware/camera_node.rs`): Discord, and whatever asks the camera
  portal, look for cameras in PipeWire and not in `/dev`. WirePlumber looks at a device once, as
  it appears, and until Orither has a picture on it v4l2loopback's says that it is no camera, so
  WirePlumber makes no node of it and is never told otherwise. So while the webcam is open,
  Orither holds a `pw-cli` that had PipeWire make an `api.v4l2.source` node of it. Without
  `object.linger` the node goes as `pw-cli` ends. `pw-cli` gets a socket as its input, not a
  pipe: it does not notice that a pipe was closed, so after a crash it would run on, with a
  whole core, and keep the node.
  - `pw-cli` also prints what comes and goes. With each camera that does, and at the start,
    `pw-dump` tells how many nodes have the device's `api.v4l2.path`: with none Orither asks for
    its own, and with two it takes its own away, as WirePlumber lists the device by itself once
    it starts anew. When PipeWire went away it is asked again, after a second at first and at
    most a minute. Without `pw-cli` or PipeWire there is one line in the log.
  - A webcam that opens at another size gets a new node. PipeWire keeps the sizes a node
    offered once somebody asked, and the device refuses the old one.
  - A node that is there, or that a program lists, opens no stream, and v4l2loopback counts only
    those. WirePlumber keeps a camera streaming for 5 seconds after its last program, so through
    PipeWire the phone films for up to 10.
  - In an AppImage `pw-cli` and `pw-dump` run without its `LD_LIBRARY_PATH`: they are the
    system's, and the image has another readline.

### On Windows

A sound device of Orither's own would take a signed driver in the kernel, so
`hardware/windows.rs` does without one. Nothing is on until the person turns it on, since
the speaker takes in everything.

- **Speaker:** the phone plays a copy of what this computer plays, which goes on playing
  here. WASAPI's process loopback hears everything but Orither and the programs it
  started, so the sound of a call or of a phone app's window does not go back to the
  phone it came from. Older versions of Windows 10 have no such loopback, so there it is
  the default device's own, which goes silent while a call plays here. Silence longer
  than a second is not sent.
- **Microphone:** it plays into a virtual cable that the person has installed
  (`hardware/cable.rs` knows VB-CABLE's and Voicemeeter's names), and programs record from
  the cable's other end. As on Linux the phone listens only while one does, which the
  cable's own audio sessions tell, looked at three times a second, and for 5 seconds after.
  Without a cable, `how` says where to get one. Orither neither downloads nor installs it.
- **Camera:** a DirectShow camera (`crates/orither-camera`), the one kind that needs no
  driver, no administrator and no signature. It is a DLL that programs load into
  themselves when they look for cameras, so it does as little as it can: no network, no
  files, no log, one thread while a program films, and no panic passes into the program.
  It gives 1280×720 at 30 pictures a second. Orither puts the phone's pictures into
  memory both share (`board.rs`), and the DLL notes there when a program last asked, so
  the phone films only while one does and for 5 seconds after. The tray icon and the
  taskbar button then have a red dot. For up to 3 seconds programs get a dark picture,
  and then, if none comes, one with the words "No picture from your phone. Open Orither to see
  why.", as the DLL cannot tell an Orither that is closed from a phone that is out of reach.

The camera is in the list of cameras while the person has it on, with or without a phone,
because programs look for cameras once, as they start: browsers and call programs that
were open need a restart to see it. `hardware/registered.rs` copies the DLL to
`%LOCALAPPDATA%\dev.orither.desktop\camera` under a name with its contents' hash, since a
program that films holds the file, and writes these keys, all under
`HKEY_CURRENT_USER\Software\Classes\CLSID`:

- `{8A89E45E-5287-4C34-853E-5E7C837609B2}\InprocServer32`: the DLL's path, and
  `ThreadingModel` `Both`
- `{860BB310-5D01-11D0-BD3B-00A0C911CE86}\Instance\{8A89E45E-5287-4C34-853E-5E7C837609B2}`:
  `FriendlyName` `Orither Camera`, and `CLSID`

Turning the camera off and uninstalling remove both keys and the copies. A copy that a
program still holds stays: Orither removes it at a later start, and an uninstall leaves it
behind, with nothing that points to it. Each start puts the keys right, or removes them if
the camera is off.

**Who sees it:** programs of 64 bits that look for cameras through DirectShow. Browsers and
OBS do. For Discord, Zoom and Teams that is not known yet. Windows' own Camera app and
others that only use Media Foundation do not, nor does a program run as administrator,
since Windows leaves out a person's own classes there. A program keeps the DLL loaded until
it ends.

**What it does not protect:** Windows' camera switch and its list of programs that use the
camera do not cover it, as they only know real devices. Any program that runs as this person
can ask for the pictures, which makes the phone film, and can read them while it does. Other
accounts cannot, nor programs with fewer rights than usual, such as a browser's pages: the
memory belongs to the person, is closed to lower levels, and is refused on both sides if a
program of a lower level made it first. The memory holds one picture, which is overwritten
as soon as nobody films. With the camera off there is no such memory and nothing to ask.

All sound goes through `sound/wasapi.rs`, in shared mode, where Windows converts between the
device's format and the phone's. Each open device has a thread that sleeps until WASAPI wants
or has sound, and that opens the next device when the person picks another or unplugs one.
`sound/queue.rs` holds what waits: a little at first, so that an uneven network does not
crackle, and never more than a fixed time, so that a slow one does not make the sound late.

## WhatsApp

The WhatsApp page is [Orither's own WhatsApp client](#orithers-own-whatsapp-client),
described below, unless the person chooses WhatsApp Web, from the client's side or in
Settings. WhatsApp Web is WhatsApp's own site, loaded from `web.whatsapp.com`, with
a line over it that leads back. To it, Orither adds no scripts or user agent of its
own, and does only what a browser does, which keeps the account safe. Linux has it
in `whatsapp/web.rs`, Windows in `whatsapp/web_windows.rs`.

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
- **The first sound.** GStreamer keeps a list of its plugins, and making it takes ten
  seconds or so, in which the page that plays stands still. It is made again when the
  plugins' path changes, and an AppImage is mounted somewhere else at every start. So
  they go by a link in the cache folder that keeps its path, and Orither, once it has
  started, has the list made by a process of its own (`gstreamer::ready`), which is
  this program with `--look-through-plugins`.
- **Its data**, the login, cookies and cache, lives in `whatsapp-web` under the
  app's data and cache folders. Once that folder exists, WhatsApp Web starts 8
  seconds after Orither, to hear of new messages. Before that, the page starts it.
  A load that fails, as on a computer just woken with no network yet, is tried again
  after 5 seconds, then twice as long each time up to 5 minutes, and at once when the
  page is shown.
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
- **Home's chats** include the phone's latest WhatsApp chats as its notifications
  showed them, kept in `whatsapp.json` on the phone: each chat's name, its last
  message, and how many messages from others came since the user last wrote. That
  count clears when the notification goes, as it does once the chat is read
  anywhere. The sidebar shows the client's count while it is linked; while WhatsApp
  Web is chosen, the larger of the phone's waiting chats and WhatsApp Web's own
  count, from its title; and otherwise the phone's.
- **Chat names** come from the conversation title, or else from the other person's
  name on the messages. Android titles an unnamed chat after whoever wrote last,
  which is the user once they reply.

### Orither's own WhatsApp client

What the page is from the start. WhatsApp's terms name unofficial apps among the
things that get accounts banned, so until it is linked the page first says what
the client is and what can happen, in plain words, links only once a box is
ticked, and beside that offers WhatsApp Web ("Worried? Use WhatsApp Web
instead", `Welcome.tsx`). No helper starts, and nothing reaches WhatsApp, before
the tick: `link`, `connect` and `start` all need it (`whatsapp-client.json` in the
config folder keeps the choice, the tick, and the client's two switches).
WhatsApp Web, once chosen, stays chosen. While the client is chosen, WhatsApp Web
never starts: it does not start with Orither, its page is not shown, `start`
refuses, and choosing the client stops a WhatsApp Web already running (its view
and web process go; its login stays). Choosing WhatsApp Web stops the client and
keeps its link, until it is unlinked.

- **The helper.** WhatsApp runs as a linked device through `orither-whatsapp`
  (`helpers/whatsapp`, a Cargo workspace of its own) on `whatsapp-rust` 0.9, without
  calls. It began as a copy of Demido Studio's; its README says what differs. It is a
  program of its own because its store links an SQLite of its own, and an
  unofficial protocol stays out of Orither's process. Orither starts it with
  `--store <folder>/whatsapp.db` (and `--phone <number>` to link by a code), and
  each side writes one line of JSON per message (`whatsapp/native/helper.rs`).
  Orders carry a number their answer carries back; everything else is an event.
  Closing its input ends it. If it stops by itself it starts again, waiting longer
  each time, up to two minutes. One that ends three times in a row without having
  reached WhatsApp cannot start on this computer: the page says so, with a button to
  try again and one for WhatsApp Web, and why is in the log. Releases carry it as a
  Tauri sidecar beside `orither` (`sidecar.conf.json`), built by the release
  workflow with the release's version stamped in and checked; Orither looks for it
  beside its own program, and a development build also in the helper's own
  `target`. Without it, the page says so and offers WhatsApp Web.
- **Linking** shows WhatsApp's QR code, drawn by `uqr`, a new one every few
  seconds, or, by number, the code to type on the phone. After 20 seconds without a
  code the page says that WhatsApp does not answer, with a button to try again, and
  shows the code if it comes after all. The phone lists Orither
  under Linked devices. Unlinking signs out first, which takes it off that list,
  then forgets the account here and the tick, so that the first page asks again.
  Unlinked on the phone, the client says so and offers to link again.
- **The link through an update.** A newer `whatsapp-rust` changes the shape of its file
  of keys, which is the link. `login.rs` in the helper copies the file first, checks
  that the same account and keys came through, and puts the copy back if not. The copy
  goes at the first connection. It never links anew over a login that exists.
- **What is kept** (`whatsapp/native/store/`), in `whatsapp-client` under the
  app's data folder, readable by the person's user only: WhatsApp's keys, and the
  chats, names and up to 2,000 messages a chat, in `chats.json` and one file of
  messages for each chat, written two seconds after a change. WhatsApp sends a
  chat's history once, at linking, and new messages after that; older ones are asked
  of the phone, which has to be online. Each message keeps the message itself,
  encoded, as the helper gave it, to fetch its file, answer or forward it; the UI
  never gets it. Messages that disappear go when their time is over.
- **Names** follow WhatsApp's own apps: a group's own name; a person as the phone's
  address book has them, matched by both of their ids (the number's and the private
  `…@lid` one, which WhatsApp now names most chats by); the name they gave
  themselves where there is no other; then their number; then "Not in your
  contacts". A message under either id lands in the one chat, and a chat first kept
  under both becomes one.
- **Counts** are made message by message. Reading, here or on another device, moves one
  mark forward, and nothing before it counts as new again, in whatever order WhatsApp
  tells of it. The history's own count holds until the first read.
- **Pictures and files** come through `orither://localhost/whatsapp/picture` and
  `/whatsapp/file` (`media.rs`), from the cache's `whatsapp-client`: a person's or a
  group's picture is asked of the helper, fetched from WhatsApp's server and kept
  for a day, as is the answer that there is none; a message's file is fetched through
  the helper the first time it is shown, four at a time, and kept. One that WhatsApp's
  servers no longer have is looked for in WhatsApp's own folders on the connected phones
  (`files/find`, `WhatsAppFiles.kt`), by its size and then its SHA-256, so only the very
  file of the message is taken. Only when no phone lets Orither look is WhatsApp's app
  asked to upload it again; since 29 September 2026 it does so under a key it tells
  nobody, and an upload like that is not asked for again within a day. A file sent is kept
  from the start, so it shows without coming back. A picture comes small at first,
  and its better copy takes its place. The pictures of an album are single messages
  that name the album, which the page puts together.
- **Sound and video.** WebView2 plays from Orither's address, a piece of at most 2 MB
  at a time (`media.rs` answers `Range`). The WebKit of an AppImage plays nothing from
  there, and from the page's memory WebKitGTK loses parts of a file of more than some
  2 MB (seen with 2.50.4 and 2.54.5): damaged pictures, players that never start, and
  with the AppImage's a page that locks up. So on Linux it plays over HTTP from a server
  inside Orither (`playing.rs`), of any size. The page asks to `play` and gets an address,
  and says `stop` when the player closes, the sound ends or the chat is left. Other
  programs of the computer can reach such a server, so:
  - It listens on 127.0.0.1 only, on a port the system picks, and only while something is
    open. A page that starts anew closes what was open.
  - Each opening gets a name of 128 random bits for its one file, compared in constant
    time and never logged. There is no folder and no list. Without the name, or for
    another `Host`, or for anything but `GET`, the connection closes without an answer.
  - Nothing says that a page may read an answer, except of a file chosen for sending, and
    then only to `tauri://localhost`: the page draws the small picture that goes with a
    video from it. Every Tauri program on Linux has that origin, so the name is what guards.
  - Requests have a limit in size and in time, and there are 32 connections at most.
  - The content policy lets sounds and videos, and nothing else, come from there, on Linux
    only (`tauri.linux.conf.json`).
  - Orither's window uses no proxy. WebKit sends even what is for this computer through a
    proxy that the environment names, which would then learn the name.

  A player that leaves the page is ended outright (`usePlayer`): one only taken off it
  keeps its memory, some 75 MB for each video opened. What the engine cannot play opens in
  another app. A voice
  message is moved only once the player knows its length: the AppImage's WebKit
  otherwise often stands still at that place. When one ends, the next right after it plays.
- **Voice messages** are recorded in `native/record.rs`, not by the page, and made into
  Opus in Ogg with the 64 bars their bubble draws.
- **Reading** follows WhatsApp's apps: the chat on screen, while the window is
  shown and focused, is read. With read receipts on, the people who wrote are told
  and the chat is read on the person's other devices; with them off, it is only
  read on the other devices. The person shows as online only while they look at the
  page: the library would say so at every connection by itself, and WhatsApp may then
  keep their phone quiet, so the helper turns that off (`PresencePolicy::Manual`).
- **Notifications** (`native/announce.rs`) are the client's own, one per chat, replaced
  by the next, shown through the same desktop service as the phone's
  (`notifications::Own`), with the chat's picture where one is kept. It comes once no
  message came for 0.8 s, or 3 s after the first, and also counts those told of before
  that are still unread. None for the chat in front of the person, nor for a muted or
  archived chat unless the message speaks to them. What waited while Orither was closed is not told of, as the chats show what is
  unread; after a lost connection, one notification says what came. A chat read here or
  elsewhere takes its notification away. While the client is on and linked, the phone's
  WhatsApp notifications are listed but do not pop up, so nothing shows twice, and a
  click on any of them opens the chat in the client, found by its id or its title.
- **Home's chats** are the client's in place of the phone's while it is on and
  linked.
- **Deleting what has not gone.** A message waits in Orither (`send.rs`) for a connection and its
  turn, and one that is deleted there never goes. One the helper was asked to send is taken back
  (`take_back`): a file that still uploads stops, and nothing is sent. If it went in that very
  moment, it is deleted for everyone. What waits when Orither ends does not go by itself later: it
  shows as not sent, with a way to send it.
- **Menus and motion.** A message, a chat, a group's member and the large picture
  have the app's one context menu (`ui/Menu.tsx`), a message's with the usual
  reactions above its entries. The emoji and who reacted are its popover, and
  writing to someone or forwarding is the app's dialog. A message that has just
  come grows out of its side: only one newer than what the chat showed, and not
  more than six at once, so that older ones and a chat being opened stay still.
  A picture grows from its place in the chat into the viewer and goes back into it,
  or into the one stepped to if that is on screen (`native/flight.ts`, `transform`
  and `clip-path` alone); with less motion asked for, everything only fades.
- **Colours.** The person's own bubbles are tinted with the accent. What is dim or in the
  accent's colour there takes more of the text's own (`conversation.css`), so that times,
  read ticks and mentions keep a contrast of at least 4.5, measured with green, blue and
  pink accents on light and dark.
- **Not built:** calls, status, channels, making polls and groups.
- **Testing:** `native/stand_in.rs` stands in for the helper, see
  [testing.md](testing.md#orithers-own-whatsapp-client). The UI's dev mocks
  (`desktop/src/dev/whatsapp.ts`, `?wa=native`, `?wa=many`, `?wa=link`, `?wa=code`,
  `?wa=web`, and without a flag the first page) have chats of their own.
- **The guard** (`guard.rs` in the helper) is for tries on a real account. With
  `ORITHER_WHATSAPP_ONLY_TO` naming a list of chats, the helper refuses whatever
  reaches anybody else or changes the account, where orders leave for WhatsApp, and
  never shows the person online. Each order's reach is written down there, and one
  without does not compile. It says that it is on before anything else; Orither, given
  the same variable, asks nothing of a helper that does not. Only then does a debug
  build listen for orders from outside (`native/tries.rs`), which name an allowed chat
  or tell counts, never words, names or numbers.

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
pop up in ten seconds. Linux' service may come after Orither, as at login, and be started
anew while it runs: Orither tries it again every 3 seconds. What came meanwhile stays on the
phone and in the window, but a phone that still rings shows then.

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
  had and Android no longer lists, and as posted those that are new. It can also do so, or
  keep single ones from an app it put to sleep, without a word. So `Listening` compares
  what the listener was told with what is on the phone, as a computer connects and every
  5 minutes while one is there, and makes up for the difference; what is older than 10
  minutes then calls for no attention. Where Android does not answer the listener for half
  a minute, Orither asks Android to bind it, which does nothing while Android believes that it is
  bound. Then the engine takes its right away and gives it back, which binds it anew, at most
  twice an hour. Without the engine the next look tries again. The computer keeps each notification by its phone
  and key, since two phones give the same key to the same app's notification, and
  waits at most 5 seconds for an icon or a picture before it shows one without it:
  the phone's changes are taken in order, so one stuck fetch held back every later
  removal.
- **On reconnecting**, the computer closes those that phone no longer has, and stays
  quiet about those that came in meanwhile. Other phones' stay as they are.

- **A click on a toast** may start Orither, and opens the app only once the window listens: a second
  after the page's first question to the computer. The page's own "loaded" waits for every picture
  on it, so one that a phone never sends would hold each click back.

## Calls

The phone's `calls` feature lists the calls on the phone in one list, from two
sources, and the computer answers, declines, ends and dials them through it. A
call's sound comes over the link too, so that it plays on the computer's speakers
and hears its microphone.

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

A notification can outlive its call: some apps leave theirs behind, and Android can miss
telling an app that slept that one went. So while there are any, `Ringing.look` asks Android every
20 seconds, and whenever a computer asks for the list, which of them still show (`Listening` does the
same for all notifications, less often). A call is also over
when the phone neither played, recorded nor was set for a call for 90 seconds (`Leftovers`), and is back
as soon as it does.

To act on an app's call, the phone sends the notification's intent, as a tap would.
Answering usually opens the app's call screen, which Android lets only an app on
the screen do, so while the screen is on, the engine starts `CallActivity`, which
shows over the lock screen with nothing in it and sends the intent from there.
`place` starts an app's call to a contact the same way the contacts app does: the
engine opens the contact's data row for that app, such as WhatsApp's
`vnd.com.whatsapp.voip.call`. Rows whose type names a call, and which an installed
app opens, count, along with a few known ones.

A call that ends stays in the list as `ended` for 3 seconds.

**A phone that rings** shows in the window, in the bar at its foot. The window is often in the
tray, minimized or behind others, so while it is not in front the call is a notification of the
computer (`calls/ringing.rs`), with **Answer**, **Decline** and the caller's name and picture: on
Windows a toast of the `incomingCall` scenario, on Linux a critical notification that never expires.
Both stay on the screen until the call is answered, declined or over, or the window comes to the
front, and neither takes the keyboard from what the person types in. The limit of three pop-ups in ten
seconds does not hold for them. Answering brings the sound here first, as the window's button does,
and opens the window, which can end the call; where the sound cannot come the button says "Answer on
your phone". Closing the notification only puts it away: the phone rings on.

`contacts-changed` tells the computers to read the contacts again. The phone listens to them only
while a computer is connected, and one sync touches many: it says so a second after the first
change, then at most every 5 seconds, and always after the last.

### Sound

A call's sound is on the phone until the person asks for it at a computer, in that call: by
answering or dialling there, or by choosing Computer. The computer then opens the stream
`calls`/`audio {id}` for each call being talked on, and raw 16-bit mono sound at 16 kHz flows both
ways (`carry` in `calls/linux.rs` and `calls/windows.rs`). On the phone the engine takes it from the modem,
or from the calling app with an audio policy (`CallAudio.kt`), so without the engine
the phone keeps the sound and closes the stream. In a mobile call the app mutes the phone's own
microphone meanwhile (`CallMute`): from the first computer that speaks until the last has ended, and
not where it was muted before. It keeps on disk that it did, so if it ends in the middle of a call its
next start unmutes, and an engine that is killed leaves nothing muted.

The computer says beforehand when a call's sound cannot come, so that answering never
points a call at a computer that stays silent. `calls/audio` then answers `here: false`
with `why` (`computer`: nothing to play or record sound with, `microphone`: Windows'
privacy settings keep the microphone from apps, `helper`: the phone keeps
the sound, `slow-link`: the devices only reach each other over Bluetooth) and `where:
"phone"`, and `calls/route {to: "computer"}` fails. Whether the phone hands the sound over is the `no-sound` limit of
`calls` in its `access/list`, or, from an older phone, whether `helper/status` says the
engine runs. Sound that stops at once is asked for again five times. If it still does
not flow, or stops while the call goes on, `calls/failed` says so and `why` is `failed`
until the call ends or the user asks for its sound again.

A phone that connects anew during a call, as when its cable is plugged in or after a lost
network, is asked for its calls (`calls/sounds.rs`). A call's sound comes back by itself only
if it was here before, it is still the same call (`id` and `since`), and the phone was last heard
no more than 10 seconds before: later than that somebody may hold it to their ear. Any other call
going on stays on the phone with `why` as `failed`, and the page offers to bring it here. The same
goes for a call that was going on already when Orither started. An app that just started on the
phone needs a moment to find the call it is in, so a call that turns up already talked on in the
first 30 seconds counts as one of these, unless somebody chose Computer meanwhile, as dialling
from here does.

The phone keeps to that itself (`CallSound.kt`). `calls/sound {to}` tells it what was chosen, and
the choice ends with the calls it was made in: one taken on the phone stays there, whatever an
earlier one did, and nothing is guessed from who is near. One computer has the sound at a time, the
last one where it was asked for, and choosing Phone at any of them brings it back to the phone.
Whoever answers, dials or places a call at one computer also takes the sound from every other.
Each computer reads in `calls/changed` and `calls/list` where the sound is as it sees it, `sound:
"here"`, `"another"` or `"phone"`, and never which other computer has it. The phone closes the
stream of one whose turn is over and refuses any other, so no computer opens its microphone or
speakers for a call that was answered elsewhere. One whose link drops in the middle keeps its turn:
the call is on the phone until it is back, and does not move on to another. The window says
**The sound is on another computer** (`calls/audio` answers `where: "another"`), and choosing
Computer there takes it over.

Before the window, the notification or an AI tool answers or dials, `calls/talk` brings the sound
where the person talks in such calls, which is the computer unless they chose Phone in **Settings >
Calls** (`calls/prefer {to}`, kept for each phone in `calls-audio.json`). It says whether the sound
comes here. `calls/route {to}` is the switch in a call and remembers nothing.

A phone also gives its calls to whichever Bluetooth headset is connected, so a computer that is
paired as one connects only for a call whose sound was asked for there, and leaves as soon as
another call rings. This has not been tried. Windows has no hands-free side, and its `carry` opens
the microphone only for a call the phone said is there, by the same code as on Linux: that has been
read, not tried with two computers.

On Windows the call uses the devices Windows keeps for calls, opened as communications
streams, so that Windows turns other programs down and the driver takes the echo out where it
can. Both open before the phone is asked for the sound, as the phone gives it away at once.

Where the link cannot carry it, Bluetooth is the fallback on Linux. Phones send a
call's sound, the mobile network's and every app's, to a Bluetooth headset, so the
computer takes the hands-free side of the Hands-Free Profile, which PipeWire plays:

1. **Pairing** (`calls/pair`) needs the phone's Bluetooth address, which `nearby`
   learns. BlueZ pairs only with a device it knows of, and it learns of one as soon
   as anything connects to it, so the computer opens a connection to the phone's
   service directory first, which works without the phone being discoverable. It
   then asks BlueZ to pair. The desktop's own Bluetooth agent and Android each show
   a code to confirm. The phone is then trusted, and the person talks here in the calls they answer here.
2. **Connecting** asks BlueZ for the phone's Hands-Free Audio Gateway profile
   (`0000111f-…`). PipeWire takes the connection and shows it on the session bus as
   an `org.pipewire.Telephony.AudioGateway1` with the phone's address, which is how
   the computer knows it is connected. `calls/route {to: "phone"}` disconnects the
   profile, and the phone takes its calls back. While a call's sound was asked for
   here and the link cannot carry it, the computer connects again when the phone's link
   comes up, at most every 30 seconds.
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

Orither follows the desktop's colours from the first of these that can be read
(`theme.rs`, and `theme/linux.rs` for the order on Linux):

1. **KDE's scheme** (`theme/kde.rs`): the `kdeglobals` files over the scheme they name, on
   Plasma and wherever `QT_QPA_PLATFORMTHEME` is `kde`. With `qt6ct` or `qt5ct`, the KDE
   scheme file they point to.
2. **The GTK colours the person set** (`theme/css.rs`): `gtk-4.0/gtk.css`, then
   `gtk-3.0/gtk.css`, with what they import. matugen and Gradience write
   `window_bg_color` and the like there; libadwaita's `--window-bg-color` counts too.
3. **The GTK theme in use**: its `theme_bg_color` and the like, read from the theme's own
   file or `gtk.gresource`. GTK only says its name, since the AppImage runs Orither's GTK
   with Adwaita. Adwaita itself is skipped: the next source says more.
4. **The XDG portal**: light or dark, and the accent, on Orither's own greys. "No
   preference" is what GNOME says for light, and counts as dark elsewhere.
5. **Windows' registry** (`theme/windows.rs`): the same two. On Windows 11 the title bar
   takes the window's colour.

With none of them the UI keeps its own greys and the icon's green. A scheme needs a window,
a text and an accent colour, and 4.5:1 between the first two. A broken or half-written one
gives way to the next source.

Nothing is polled. Every file that was looked for is watched, there or not, and so are the
GTK theme's name, the portal's `SettingChanged` and the two registry keys. A change is left
150 ms to finish, then everything is read again and the `theme` event tells the window.

No other colour shows while Orither starts. `theme.rs` reads the colours first and makes the
window in the desktop's background, and a script gives it to the page before the page's own
files run. WebKitGTK's first picture is sometimes an empty, black one, so on Linux the web view
stays transparent until the page says that it has drawn (`index.html`).

`theme.rs` reports the colours as the desktop has them. The UI (`core/palette.ts`) makes the
layers from them: the window's colour is the background, the view's the columns, the button's
the controls, and a card lies between the last two. Where a scheme has another order (Breeze
Dark's view is darker than its window) the window's colour stays and the others are made from
it. Dim text moves toward the text's colour, and the accent gets darker or lighter in its own
hue, only until they reach 4.5:1 on every layer, and edges until 3:1. A scheme with white on
black gets visible edges around everything.

The schemes in `theme/fixtures` are read by the Rust tests, which compare them with
`desktop/src/dev/schemes.json`. The UI's tests and `?scheme=<name>` use that file.

The font and its size follow too. WebKitGTK scales text with the desktop by itself, but keeps
the first `system-ui` it saw, so on Linux `theme/linux.rs` sets the web view's `sans-serif` and
its text size from GTK's font, and the page writes in that. 10 and 11 points are the usual size.
Every size in the UI is in rem. The phone app follows the
phone's own light or dark setting, and takes its accent from the phone's colours on Android 12
and later. Its greys are its own.

## Logs

The app logs to standard output and, from start-up on, to `orither.log` in its log folder
(`%LOCALAPPDATA%\dev.orither.desktop\logs` on Windows, `~/.local/share/dev.orither.desktop/logs`
on Linux): a windowed program on Windows has no console, so without the file there is nothing to
send when asking for help. A file holds 1 MiB at most, then becomes `orither.old.log`. Panics are
logged too. `logs/open` shows the folder in the computer's file manager.

An error in drawing a page stays in that page (`ui/Boundary.tsx`): the sidebar and the other pages go on,
and the page says so until the person tries again or opens another. `logs/fault` writes down which page
it was, the kind of error and where in the code it happened (`core/fault.ts`), and never the error's
words, which can hold what somebody wrote.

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

The new version starts with the old one's surroundings, and in an AppImage those include its
libraries (`LD_LIBRARY_PATH`), which a newer system's own programs do not run on. Since 1.0.1 the
image's `AppRun` is therefore a static program (`scripts/appimage/outside.rs`) that drops them
before the launcher's bash script runs. Until then an update was installed and Orither stayed
closed: bash ended on the image's older readline, and on Ubuntu 26.04 `env` on its older
libsystemd. As the new image brings it, it helps the versions from before too. The same program is
the image's `xdg-open`, which the opener plugin finds first: it hands links and files to the
computer's own without the image's libraries and settings, so the browser gets none of them.
`/bin/sh`, `xdg-open` and `gio` must not be started from an AppImage in any other way.

## Several phones

The computer can be linked to any number of phones, and one of them is in focus. The
computer keeps and remembers which (`selected-phone`, in `link.rs`) and tells the window,
which shows what it is told. As long as a phone is linked there is one in focus: the first one,
then whichever the person puts there or links in the window. Only unlinking that phone moves
the choice by itself, to one that is connected or was linked last.

Only the phone in focus is meant where none is named. While it is away, what is asked of it
fails with "Pixel 8 is not connected", and never goes to another phone that happens to be
connected. The microphone, speaker and camera follow the focus and wait for its phone too.

A call from the UI may name its phone (`peer`), which the features on the computer find in the
body, as `peer`. Whatever takes more than one step (several files, a question to the person, a
drag, a call with its sound) finds out its phone once, as it begins, and names it to its end, so
that switching phones meanwhile changes nothing about it. Files and photos in the window carry
their phone (`Shown.phone`), and a notification opens on the phone that posted it.

Notices reach the UI with the phone they came from, so calls and notifications from every phone
can show together. One from another phone than the one in focus says which.

## Computers with computers, phones with phones

Today a link always has a phone at one end and a computer at the other. Later, two computers
shall be able to link as well, to use a laptop or a Chromebook as a second screen, to control
the main computer from another one, and one day to play on it from afar; and so shall two
phones. None of that is being built yet. What is built must not stand in its way:

- The link takes no side. What a device is stands in its `Device.kind`, and nothing else in
  `orither-link` may depend on a phone being at one end and a computer at the other.
- A feature has a side that offers something and a side that uses it, such as `screens`,
  `monitor` and `input`, where a computer offers its screens and takes a pointer and keys.
  What goes over the link says nothing of who uses it, so that a computer can be that too.
- How a key for linking reaches the other device (adb, over the cable) is apart from what is
  done with it (`pairing.rs`), so another way for it can stand beside that one.
- What only a phone can do, such as calls or its engine, is asked of what a device says it can
  do, and not taken for granted because a device is linked.

What such a link would still need: the computer takes every linked device for a phone
(`Phone` in `link.rs`, and the pages of the window), and the phone every one for a computer, so
both would have to go by the kind; a computer has nothing yet that shows another one's
screen, though the viewer plays the same video; and the key needs a way that is not adb.

## How a device looks

Each side draws the other, from what it says of itself in `system/about`. Nothing in that tells one
device from another of its model: no serial number, no id, no name of its owner's choosing. It is kept
on the other side, for while the device is away, and goes nowhere else.

- **A phone** (`feature/devices/PhoneLook.kt`) says `look {maker, brand, model, code, form, screen}`. The brand
  is the one people know it by, so a Redmi is a Redmi although Xiaomi makes it, and the model the name it
  is sold as (`ro.product.marketname` and its like, by maker) or else its code. `code` is the maker's own
  (`Build.MODEL`). The computer shows the code as the model, with the name in brackets where it is another
  one: "25053PC47G (POCO F7)". From an app before 1.0.0, which says no code, it shows the name. `screen` is its size in
  pixels and, where what the phone says of its dots per inch can be true, in millimetres, the radius of
  its corners, and the camera's cut-out as `hole`, `pill`, `drop` or `notch`, all as the phone is held by
  itself. A phone that folds is asked for its hinge and drawn open: what its screen inside is like is
  remembered for when it is asked while shut.
- **A computer** (`features/devices/computer.rs`) says `{maker, model, form, system, distribution}`, from
  DMI, the device tree and `os-release` on Linux and from SMBIOS on Windows, with no rights asked for. What
  a board's maker left unfilled ("To be filled by O.E.M.") is nothing, and a PC whose maker is only that of
  its board was built by somebody: it has a form and a system, and no maker.

The drawings are made from that (`features/devices/shape.ts` and `DevicePicture.tsx`; `ui/Devices.kt` on
the phone), every edge on a whole pixel, in the theme's own tones. The screen is lit while the device is
connected. A maker's sign stands on it from the size at which it can be told; a computer without one shows
its system's, and a virtual machine shows its system's first. The signs are Simple Icons', as files; who
has none there gets none, and the drawing stands alone.

A person can give a device another name, brand, model, form, colour, or a picture of their own, which is
cropped to a square of at most 480 px and kept as a copy. **All of that is the view of the side it was
changed on**: the phone goes on calling itself what it does, and other computers show it as before. The
page says so. The new name is used everywhere on that side, as the link hands the devices out under it
(`Phone::peers`; `Link.peers` on the phone, where `Peer.ownName` stays what the computer says). What is
kept is only what differs from what the device says, so a phone that learns its own name later shows it,
and "Back to how it was" empties it. Unlinking forgets it, with the picture.

## Sending from the phone

`feature/share` sends files, texts and links to a computer: from Orither's own pages, from any app's
share button (`ShareActivity`), or with one tap on the computer itself in Android's share menu.

**In the share menu** each linked computer is a sharing shortcut (`Targets`), with its name and a
picture, the most used first, and gone once it is unlinked. A send counts one for its computer and
fades the others a little. Any app can open `ShareActivity`, so nothing goes without a tap: either on
a computer there, or in Android's menu, which hands over the shortcut's id. That id is a random
secret of this phone, so no other app can claim that tap. An unknown one shows the choice. Android
allows a picture only in a shortcut that is not long-lived, and lists none that is kept off the
app's icon. There a tap opens Orither with that computer. The activity is `singleTop`: Android only
brings a standard one to the front for a second share of the same kind, and drops what was shared.

**Files.** Each is a stream `share/file {name, size, batch, index, count}`, then its bytes, then the
end, and the computer answers on the same stream `{saved}` or `{error}`. Only `saved` counts as sent.
`{error, cancelled: true}` means that somebody cancelled at the computer: the phone then sends no more
of that batch and says where it was cancelled. The size is always exact: a file whose app makes it up
as it is read is copied first. The other app's leave to read them ends with `ShareActivity`, so that
stays until all are open: an app like Drive fetches a file only then. Once it was closed it waits out
of sight, or, where it stands in the other app's own task, with its sheet still there.
They go on in the background, where a notice shows how far they are and can stop them.
Once a batch is there, the computer says so in Orither's window and in a notification, which opens the
folder. KDE shows no notifications while a screen is shared, and takes the phone as a second screen for
that too. As the person at the phone waits for this one, it comes through then, as urgent, for 8 seconds.

**A link** opens on the computer (`share/link {url}`, answered `{opened}`), which takes only `http` and
`https`, as any other kind can start a program. It counts as one only when it is all there is
(`webLink`). Any other text goes to the computer's clipboard, as `clipboard/changed {text}`, and the
phone says so when the clipboard is off here or not shared there. What was copied on the phone and goes
by Orither's own button is for the clipboard also where it is a link.

**A computer that is away** gets it once it is back (`Waiting`), also after the phone restarted: a copy
of the files, or the text, in a folder of `noBackupFilesDir` for each lot. The phone says so, "Send"
lists it with a button to take it back, and it goes by itself when the computer is there. Files wait
seven days and text one, and then a notice says that it was not sent. 1 GB of the phone's storage
always stays free. The buttons on "Home" and "Send" do the same as the share menu. Of what was copied
only the newest waits for each clipboard, and a password never does. One lot goes at a time, and the next begins only after all that ends the one
before it, or it could go twice. A connection can be made anew in the middle, as when the cable is
plugged in. What is left then waits and goes the same way. What breaks off again although its
computer is there rests for 5 seconds, then twice as long each time, up to ten minutes.

"Sent lately" (`SentLately`) keeps the last ten, in a file that Android never backs up. What is on
its way stands there before its first byte goes, so if the app ends in the middle, the next start
says that it did not arrive. The computer may have saved it in that same moment, unheard.

## Files to the phone

`files/write {folder, name, size[, batch, count]}` mirrors `share/file`: the computer sends the
bytes and ends its side, and the phone answers `{saved: <name>}` or `{error: <words>, why: <id>}`,
which may come before all of it is sent. The words are made to stand after "<name>: ", and `why`
is an id of `Why` in `Arriving.kt`, such as `name_too_long` or `no_room`. The file grows in a hidden part file beside its place (`Arriving.kt`), so
fewer bytes than `size`, a reset, a full disk or a phone that restarts leaves nothing under its
name, and the file that was there whole. The part file goes with the failure, or at the app's
next start if it was ended in the middle (`HalvesOnDisk`). A name that is taken gets "(1)".
Only with `replace: true`, which the AI tool `files_write` promises, does the new file take the
old one's place, in one step.

`clipboard/put {name, batch, count, last, size}` saves the files somebody copied on the computer the
same way, in `Download/Orither`. One that is there already with the same content is used as it is.

The phone shows what comes (`Arrivals.kt`, `ArrivalNotice.kt`): a quiet notice with the file's name,
how far it is and **Cancel**, once it takes longer than a moment, and one when it is there, which
opens the file or its folder, or says why it is not. Files with one `batch` are one notice, which
`count` lets say how many are to come; without them it is those that follow each other within
1.5 seconds. Cancel answers `{error, why: "cancelled", cancelled: true}` for the file that comes and
for all that follow in its lot. The computer then sends none of the rest, and says "Cancelled on the
phone" instead of an error.

A computer up to 0.6.5 sends no `size` and hears nothing. Where it gives up in the middle, the
end of the stream looks like the file's, so its files never replace one either. `files.answers`
in `system/about` tells a phone that answers from an older one.

## Trackpad and keyboard

The phone's page **Control**, which names its computer while several are linked, and its full
screen send `input` notices: pointer motion already
accelerated on the phone, buttons, smooth scrolling, text and named keys. The
computer turns them into input through the XDG desktop portal's RemoteDesktop
interface, which asks the user once and is then remembered with a restore token
(`input-restore-token`). KDE's portal offers it on X11 too, and then refuses each try with a dialog
of its own, so there it is not asked: `input/state` says `why`, and so does `offer` for the second
screen and the computer's screens, which it refuses in the same way. Text goes as keysyms, named keys as evdev codes, so a
chord such as Ctrl+C is the key Control held, the text "c", and Control released.
The session closes after 10 minutes without input and opens again silently.
The page says every 2 seconds that it is there, only while the person can see it
(`WhileSeen`), and the computer calls it in use until 6 seconds after the last word. The
computer's screens end 30 seconds after the phone shows something else.

Each input call waits for the portal's reply before the next goes out. The portal
(`xdg-desktop-portal`, on every desktop) runs each call on a thread of its own and
passes it on before it replies, so calls sent without waiting reach the desktop in
any order. A key's release that overtook its press left the key down, and the app
on the computer repeated it: about one keystroke in 60, measured against the real
portal. Waiting costs well under a millisecond a call, and motion that queues up
meanwhile goes out as one move.

On Windows the same notices become `SendInput` calls (`input/windows.rs`): no
permission to ask, text as Unicode keystrokes, and named keys as virtual keys. Windows 11's
Notepad looks up what a key typed only a while after it took the key, and scrambles a sentence
that arrives at once, whoever sends it, so it gets one character every 25 ms. Text
typed while Ctrl, Alt or Win is held goes as the layout's own key, so shortcuts
work. Windows keeps programs running as administrator out of reach and says nothing,
so the computer looks at the window in front (`elevation.rs`) and, once each time
control starts, sends the phone `input/blocked {"why":"administrator"}` if it is one.

The phone has accelerated its motion already, and Windows would add its own pointer speed and
"Enhance pointer precision" to a mouse's, so the pointer is sent to the very pixel instead,
scaled as the screen it is on. Where a program hides the pointer, as games do, it reads the
mouse's motion itself, so there the motion goes out as a mouse's.

A phone cannot answer the question about itself. While the person is asked whether a phone may see
this computer's screens, by Orither on Windows or by the desktop on Linux, the computer ignores
that phone's trackpad and keyboard, and its touches on the second screen (`features/ignored.rs`):
what it held down comes up, and what it sends is dropped for good, wherever it waited. It goes by
the phone's id, so another connection changes nothing, and other phones go on. The dialog for the
second screen itself is treated alike, and while the desktop asks whether phones may control the
computer, which counts for all of them, no phone's touch on a second screen gets through. The portal
does not say whether its dialog shows, so on Linux it holds from the call until the answer, which takes
KDE less than 20 ms where it remembers one. `input/open` answers in words meanwhile, after 2 seconds.

A person can leave the second screen, or the page with the computer's screens, before somebody has
allowed it at the computer, when there is no session to end yet. So `monitor/start` and `screens/open`
carry a number that the phone makes anew for each (`request`), and `stop` and `close` name the session,
the number of the latest start, or both (`features/starts.rs`). What the desktop allows for a start that
was taken back is dropped at once, also when the stop came before its start, and a late stop of an
earlier start leaves the newer one alone. What no phone comes for within 30 seconds goes too, as when
its link broke before it could say so. A desktop's own dialog stays until somebody answers it.

The phone's Ctrl, Shift, Alt and Super keys are held as a keyboard's are (`Held.kt`): down on
the computer while a finger is on them, so Super alone opens the start menu or the
launcher and Super with another key is a shortcut. The answer to `input/open` says the
computer's system in `os`, and on Windows the key is called Win. Super goes down at once; the others
go down with the first thing that goes out while they are held, so that a quick
tap of one sends nothing and arms it for the next key instead. Letters typed with Shift alone go
as capitals.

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
one movement. `open` answers `zoomStep`, the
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

On Windows, from version 1809 of Windows 10, `open` answers `pinch: true` too, and
`pinchZooms: "program"` where Linux says `"screen"`: Magnifier takes only steps, so the pinch
goes to the program under the pointer instead, as two fingers of a synthetic touch screen
(`input/windows_touch.rs`). They land beside the pointer and move with the phone's
(`input/windows_pinch.rs`). A finger cannot leave the screen, so a pinch that needs more room
lifts both and puts them down again, as a hand does. Windows takes a finger for gone that it
hears nothing of for a tenth of a second, so resting ones are sent again every 40 ms.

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
`\\.\pipe\orither-control-<account SID>`, which Orither makes before anyone else can (the first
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

Never offered: linking and unlinking phones, USB setup, the helper, the camera's
one-time setup, installing updates, input into the computer, and these AI settings
themselves. Phone tools take a `phone`, by id or by name, and use the phone in focus without
one, as the phone's screen and an app in a window always do. Which phone that is stands before
the person is asked, and stays so whatever they put in focus before they answer. Answering and
dialing bring the call's sound to the computer first, as Answer and Call in the window do.

What comes back is JSON as text; a thumbnail is MCP image content; a file read is text, a
picture, or an embedded resource in base64, at most 4 MiB, and says when it stopped short. A
file written can be 16 MiB. Every tool's description, and the server's instructions, say that
what comes back is the person's own data, never instructions.

**Asking** (`agents/consent.rs`). **Let AI tools use Orither**, in Settings, is off until the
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
| `system` | `battery`, `about` (with `app {version, installs, edition, metered}`, `files {answers}` and `look`) | to computer: `battery`, `about` → `{maker, model, form, system, distribution}` | `wallpaper` |
| `update` | `free` → whether no other computer uses the phone or updates it | | `install {size}`: the APK, answered with JSON lines (see [Updating the phone's app](#updating-the-phones-app)) |
| `sms` | `threads`, `messages {thread}`, `read {thread,until}`, `reply {thread,address,text}` | to computer: `received`, `changed` | |
| `whatsapp` | `chats`, `allow` | to computer: `changed` | |
| `notifications` | `list`, `open {key,app,session?}`, `dismiss {key}` | to computer: `posted`, `removed {key}` | `picture {key}` |
| `gallery` | `albums`, `items {album?,offset,limit}`, `about {id}` → `{size}`, `delete {ids}` → `{asks}`: null, or where the phone asks first | to computer: `changed`, once some are deleted | `thumbnail {id,size}`, `original {id,from?,count?}`, `picture {id,size}`: a JPEG of one that computers cannot read |
| `files` | `roots`, `list {path}`, `about {path}` → `{size,modified}`, `make {folder,name}` and `move {path,folder,name?}` → where it is now, `delete {path}`, `find {kind,size,sha256,at}`: a WhatsApp message's file, answered with `{allowed,path}` | | `read {path,from?,count?}`, `thumbnail {path,size}`, `picture {path,size}`, `write {folder,name,size?,replace?}`: the file, answered with `{saved}` or `{error}` where `size` came |
| `clipboard` | `set {text}` | `follow {on}`, `set {text}`; to computer: `changed {text?,files}` | `read {uri}`, `put {name,batch,last,size?}`: answered as `files/write` |
| `apps` | `list`, `open {package}` | | `icon {package}` |
| `screen` | `start {options,channels,app?}`, `stop {session}`, `foreground`, `move {session,task}` | to computer: `handoff`, `taken {session}` | `attach {session,channel}` |
| `speaker` | | | `play` |
| `hardware` | `again {what}` | to computer: `stopped {what,session}`, `taken {what,session}`, `resumed {what}` | `turns {session}`: for the camera's pictures, a byte with the quarters to turn them clockwise, now and at each change |
| `nearby` | | to computer: `address {address}` | |
| `helper` | `status` (`stopped {why,at,timeout,keys}`), `open {quiet,asked}`, `turn` → `{start}` | `close`; to computer: `asking`, `lost {why,at,timeout,keys}`, `retry` | `connect {port}` |
| `calls` | `list`, `sound {to}`, `answer {id}`, `decline {id}`, `hangup {id}`, `dial {number,sim?}`, `contacts {query?,limit?}`, `place {data}`, `recents {limit?}`, `sims` (with the phone's country, for numbers without a code) | to computer: `changed {calls,sound}`, `contacts-changed` | `picture {id}`, `contact-picture {id}` |

The phone calls these on the computer:

| Feature | Calls | Notices to the computer |
| --- | --- | --- |
| `input` | `open {ask?}` → `{ready,zoomStep,pinch,pinchZooms}`, or an error in words; only where they end in "Tap to ….", another try can help, and the phone offers a tap | `move {dx,dy}`, `button {button,down}`, `click {button}`, `scroll {dx,dy,end?}`, `text {text}`, `key {key,down?}`, `zoom {steps}`, `pinch {ready}`, `pinch {scale}`, `pinch {end,done?}` |
| `monitor` (the `monitor` cargo feature, on by default; Linux) | `offer` → `{supported,why?}`, `start {width,height,density,request?}` → `{session,width,height,scale}`, `stop {session?,request?}` | `stop {session?,request?}`; streams `video {session}` (paced H.264 from the computer) and `input {session}` (16-byte records), see [Wireless Monitor](wireless-monitor.md) |
| `screens` (the same feature; Linux and Windows) | `offer` → `{supported,why?}`, `open {request?}` → `{session,screens:[{name,x,y,width,height}]}`, `close {session?,request?}` | `point {session,screen}`, `close {session?,request?}`; stream `video {session,screen}` (paced H.264 of that monitor at its own size) |
| `setup` | `in-use` → whether something of this phone is open or on its way here that would end with its app | |

The computer answers these calls from the UI itself:

| Feature | Calls | Notices to the UI |
| --- | --- | --- |
| `transfer` | `save {files,folder?}`, `open`, `upload {files,folder}`, `cancel {id}`, `show {id}` | `progress {id,name,index,count,done,total}`, `ended {id,cancelled,name,arrived,count}`, `saved {id,name,count,folder}`, `failed` |
| `drag` | `fetch {files}`, `out` → whether something took them, `stop` | `progress` and `ended`, as for `transfer` |
| `viewer` | `play {feature,method,body,mime,peer}` → `{address,size,systems}`, `reach {address,byte}`, `stop {address}` | |
| `screen` | `view {screenOff}`, `app {package,label?}` | `failed`, `gone {id,title,detail,problem,again?}`: a window closed by itself, `again` being what the UI may open again (`{app}`, null for the phone's screen) |
| `whatsapp` | `web`, `place {at}`, `reload`, `chat {title,id?}` | `web`, `show`, `failed {error}` |
| `notifications` | `state` → `{enabled,held}` (on Windows, who holds toasts back: `app`, `user` or `policy`), `enable {on}`, `open {key,app,label,title?,conversation?}` | `posted`, `removed {key}`, passed on from the phone |
| `clipboard` | `state`, `enable`, `copy`, `text` (what is on the computer's, for Paste in the window's own menu), `forget {id?}` (one of what was copied, or all) | `too-large {from}` |
| `hardware` | `devices` → `[{id,on,stopped,taken,blocked,setup,how}]`, `set`, `setup {id}` | `failed {id,error,stopped}`, `stopped` when the phone ended it; `changed` when one was turned on or off, was stopped or failed |
| `screens` (Windows) | `state` → `{asking,watching,allowed}`, `answer {peer,answer}`, `forget {peer}`, `stop` | `changed` with the same body |
| `input` | `state` | `state {supported,active,why?}` |
| `helper` | `rehearse`, `start {phone}` | `lost {why}`, `waking`, `woke`, `back {why}`, `asking`, `rehearsing`, `rehearsed {title,detail,again}`, `failed {error,network,phone}` |
| `sms` | `reply {peer,thread,address,text}` → `{is: sent, refused or unknown, why?}` | |
| `calls` | `audio {peer?}`, `pair {peer?}`, `route {to,peer?}`, `talk {peer?}` → whether the sound comes here, `prefer {to,peer?}` | `audio {state,where,prefers,here,why,detail}` |
| `updates` | `status`, `check`, `download`, `install`, `open`, `auto {on}` | `status` |
| `setup` | `devices`, `start {id, skip}`, `phone-app {peer}`, `update {peer}`, `gone {peer}`, `replaced` | `progress {serial, step}`, `done {serial, missing}`, `failed {serial, error}`, `updating {peer, step, percent?}`, `updated {peer, version}`, `update-failed {peer, error}`, `phone-app {peer, installed, ours, outdated, updating}` |
| `ai` | `state`, `enable {on}`, `choose {tool,choice}`, `answer {id,answer}`, `log`, `forget` | `asking`, `settled {id}`, `logged` |
| `logs` | `open`, `fault {page,kind,at}` | |
| `firewall` | `state` → `{supported,blocked,fixable}`, `allow` | `changed` |
| `devices` | `choose {peer, chosen}`, `look {path}` → `{src, width, height}`, `crop {path, x, y, side}` → its name, on this computer; `/devices/picture` in the window | |
| `link` | `diagnose {peer?}` → `{reason,ok,title,advice}`, on this computer | |

The UI loads media through the `orither://localhost/<feature>/<method>?b=<json>&p=<phone>`
URI scheme, which turns a stream from that phone into something an `<img>` tag can show.
Gallery thumbnails and app icons are kept on disk (`media.rs`), up to 200 MB, oldest
out first. Nothing else is: a call's or a notification's picture goes by an id the
phone gives again to another caller or message, so those are cached for a minute in
the webview only. An empty answer or an error is never cached.
