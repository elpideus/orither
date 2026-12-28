<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/svg/wordmark-on-dark.svg">
    <img src="brand/svg/wordmark-on-light.svg" width="300" alt="Orither">
  </picture>
</h1>

<p align="center">Your phone buzzes. Leave it there.</p>

<p align="center">
  <b><a href="https://elpideus.github.io/orither/">Website</a></b> ·
  <a href="#download">Download</a> ·
  <a href="#what-it-does">What it does</a> ·
  <a href="#getting-started">Getting started</a> ·
  <a href="#status">What it can't do yet</a>
</p>

<p align="center">
  <a href="https://github.com/elpideus/orither/releases/latest"><img src="https://img.shields.io/github/v/release/elpideus/orither?label=release" alt="Latest release"></a>
  <a href="https://github.com/elpideus/orither/actions/workflows/ci.yml"><img src="https://github.com/elpideus/orither/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/elpideus/orither" alt="GNU General Public License v3"></a>
</p>

Orither puts your Android phone on your computer. It is an open source alternative
to Phone Link and KDE Connect, for Linux and Windows: link the phone once, and its
messages, calls, photos, files, apps, screen, microphone, speaker and camera are a
click away, at home or across the world. No account, no ads, no tracking.

See it in [a film of one minute](https://elpideus.github.io/orither/#film), or on
[the website](https://elpideus.github.io/orither/), which is in ten languages.

![Orither's home page, with made-up people and apps: search, the phone's apps, notifications and chats](docs/screenshot.webp)

## Download

| | |
| --- | --- |
| **Windows** 10 or 11 | [Orither-Setup-x64.exe](https://github.com/elpideus/orither/releases/latest/download/Orither-Setup-x64.exe) |
| **Linux**, any distribution | [Orither-x86_64.AppImage](https://github.com/elpideus/orither/releases/latest/download/Orither-x86_64.AppImage) |
| **Debian, Ubuntu** and derivatives | [orither_amd64.deb](https://github.com/elpideus/orither/releases/latest/download/orither_amd64.deb) |
| **Fedora, openSUSE** and derivatives | [orither.x86_64.rpm](https://github.com/elpideus/orither/releases/latest/download/orither.x86_64.rpm) |
| **Android** 10 or newer, 64-bit | Nothing to download: plug the phone in, and Orither on the computer installs its app |

These always reach the newest release. Every release, with its changes and
checksums, is on the [releases page](https://github.com/elpideus/orither/releases).

**Windows:** run the installer. It installs Orither for your account only, so it
needs no administrator rights. The installer is not code-signed, so Windows may
warn about it. Edge says that it "isn't commonly downloaded": choose **Keep** in the
menu of that download, then the small arrow and **Keep anyway**.
SmartScreen may name an unknown publisher: choose **More info**, then **Run anyway**.

**Linux:** make the AppImage executable and open it, or install the package:

```bash
chmod +x Orither-x86_64.AppImage && ./Orither-x86_64.AppImage
```

```bash
sudo apt install ./orither_amd64.deb
```

```bash
sudo dnf install ./orither.x86_64.rpm
```

**Android:** let Orither on the computer install the app, see
[Getting started](#getting-started). The first link needs the USB cable in any
case. To look at the app before that, download
[Orither-android-arm64-basic.apk](https://github.com/elpideus/orither/releases/latest/download/Orither-android-arm64-basic.apk)
on the phone. It can do only part of what Orither does, until the computer
installs the rest over the cable.

### Updates

Orither on the computer keeps itself up to date. It checks for a new version
shortly after it starts and every hour, downloads it in the background, and
installs it when you restart Orither, from the notice it shows, from
**Settings › Updates** or from the tray icon. If you never restart it, the
update installs by itself the next time Orither starts with the computer.
Every update is signed, and Orither installs only updates signed with its own
key. **Download updates by itself** in Settings turns the downloads off.

The .deb and .rpm packages update themselves too, when you restart Orither.
Installing asks for your password, as with any system package.

The computer updates the Android app too, by itself, when a phone with an older
one connects. It does so over the USB cable, on the same network, or straight over
the internet when the phone's network costs nothing, and only while no call, screen
or file of the phone is in use. **Download updates by itself** turns this off as well.

Where that is not possible, as through a relay or on mobile data, a notification on
the computer opens the phone's page in **Settings › Phones**. It shows the version
the phone has, and its **Update** button works wherever the phone is. The phone
checks that the app is Orither, signed with the same key and not older. An app from
before 0.6 cannot do that yet, so plug that phone in once.

## What it does

### Talking to people

| | |
| --- | --- |
| **Messages** | Read SMS threads, and answer a text while its notification is on the phone, or once you have read it here. One-time codes get a copy button, and pop up as they arrive. |
| **WhatsApp** | Orither's own WhatsApp client, as a page of Orither: chats drawn by Orither, linked to your phone as a device of its own, with no browser behind them. It is not WhatsApp's own program, and WhatsApp's terms name unofficial apps among the things that can get an account banned, so it says so and asks before it links. WhatsApp Web, WhatsApp's own, is one click away instead. The home page shows the latest chats either way. |
| **Calls** | Answer, decline and make calls from the computer: phone calls, and WhatsApp, Telegram, Signal and other apps' calls. A ringing phone shows on the computer even while Orither's window is closed. The call can use the computer's microphone and speakers or headphones, over Orither's link. |
| **Notifications** | The phone's notifications show up on the computer. A click opens the app in a window of its own, on the page the notification leads to, as a tap on the phone would. WhatsApp's open the chat in Orither's WhatsApp page instead. Dismiss one on either device and it goes from both. |

### Using the phone from here

| | |
| --- | --- |
| **Apps** | Every phone app is listed in Orither and opens with one click. |
| **Integrated Mode** | A phone app opens in a resizable window of its own, with its own icon and name, as if it were installed on the computer. |
| **Screen** | See and control the phone from a window, even with its screen off. |
| **Send to computer** | A Quick Settings button moves the app you're using on the phone to a window on the computer, where you left off. A tap sends it to the computer you used last, and a long press lets you choose. Closing the window gives it back to the phone. |
| **Search** | Press Ctrl+K, or just type on the home page, and open any app, chat, person or setting with Enter. |
| **Gallery and files** | Browse the phone's photos and storage, and move files both ways. |
| **Clipboard** | Copy on one device, paste on the other. Text and files both work. |
| **Several phones** | Link as many of your phones as you like. One is in focus, and the others are a click away at the top of the sidebar. Calls and notifications come in from all of them. |

### Using the phone for the computer

| | |
| --- | --- |
| **Trackpad and keyboard** | The phone becomes the computer's trackpad and keyboard: the keyboard stays up, suggesting words as it types, and the space above it is the trackpad. Ctrl, Shift, Alt and Super stay pressed for as long as you hold them, so Super alone opens the start menu and Super with another key is a shortcut. With **Zoom** on, pinching zooms the computer's screen, or on Windows the program under the pointer. |
| **Second screen** | The phone becomes another monitor of the computer: windows move onto it, and touch works on it. Over Wi-Fi, and smoothest over a USB cable. KDE Plasma 6 and GNOME. On KDE, the display settings offer it in several resolutions, and turning it upright there turns the phone's picture too. |
| **The computer's screens** | See the computer's monitors on the phone, one at a time, pick another with its number, and control the computer with the phone as its trackpad, the keyboard a tap away. |
| **Speaker, microphone and webcam** | The phone's speaker and microphone appear as audio devices on the computer, and its camera as a webcam, with the picture the right way up however you hold the phone. On Windows, the phone plays what the computer plays, and its microphone needs a virtual sound cable. |

### Underneath

| | |
| --- | --- |
| **Linking** | Plug the phone in once: Orither installs its app there, links it and turns everything on. The link needs no cable afterwards. It survives restarts and changing networks, and moves onto the USB cable whenever the phone is plugged in with USB debugging on: the quickest way, for the screen above all. |
| **Looks** | Orither takes on the desktop's colours, light or dark, and changes with them while it is open: KDE's colour scheme, GTK colours such as matugen's, a GTK theme, or GNOME's and Windows' light or dark and accent. |
| **AI tools** | Claude Code, Demido Studio or any AI tool that speaks MCP can use Orither: read the phone's notifications, texts, calls and files, and act on them each time you allow it. Off until you turn it on. |

## Getting started

1. [Install Orither](#download) on the computer and open it.
2. Plug the phone in with a USB cable. Orither shows what to tap on it, with a
   drawing of each step: **Build number**, seven times, in **Settings › About
   phone**, then **USB debugging** in **Developer options**.
3. Allow the computer when the phone asks. Orither lists what it will turn on:
   click **Set up my phone**.

Orither installs its app on the phone, links it, starts its helper there and
turns everything on, in about a minute. Nothing is downloaded on the phone, so
Android's restricted settings and Play Protect's checks on downloaded apps don't
get in the way. Orither carries Android's `adb` tool itself, so there is nothing
else to install, on Windows too.

Coming from Orither 0.6 or older? Since 0.7.0 Orither starts afresh, once, and forgets
the phones that were linked. Plug each one in all the same: Orither updates its
app, links it and sets it up again.

The helper is the part of Orither that runs on the phone with the rights of
Android's debugging tools. Android only lets a computer start it, and the
screen, apps, messages, clipboard watching, microphone, camera and Bluetooth all
rely on it. It keeps running without the cable until the phone restarts.

After a restart, Orither on the computer starts the helper again over Wi-Fi, once
the phone is unlocked. This goes through Android's wireless debugging, which Orither turns on
for a few seconds and then off again. The phone asks once on each Wi-Fi network:
tap **Allow**, with **Always allow on this network** ticked. The two devices do
not need to share the network. Android 10 has no wireless debugging, so there
the helper needs the cable after each restart.

Android forgets a computer that has not used debugging over a cable for a week.
Orither turns that limit off, so that you don't need the cable every week. The
phone tells you so, with a button that keeps the limit.

Linking, WhatsApp, calls, the gallery, files and the speaker work without it.
So do notifications, though opening one in a window needs it, and so does a
call's sound on the computer.

### Play Protect and the Android app

Play Protect blocks any app from outside Google Play that asks for SMS access, as
harmful. Orither's app asks for none: the phone's helper reads the texts.

In some countries Play Protect also refuses an app that was downloaded on the
phone when it can read notifications or touch the screen for you. Orither's full
app can do both, so it comes from the computer over the cable, and the one to
download has neither. If Play Protect asks about the app during setup, let it
**Scan app**, then install. You never need to turn Play Protect off.

## AI tools

Orither is an MCP server too, so an AI tool on the computer can read your phone's
notifications, texts, calls, contacts, files and photos, and answer or place calls, open
apps, copy or save files for you.

1. Turn on **Settings › AI tools › Let AI tools use Orither**. Until then every AI tool
   is refused.
2. Add Orither to the AI tool. Settings shows the command for this computer, such as
   `~/Applications/Orither-x86_64.AppImage --mcp`, or `orither --mcp` from the .deb or
   .rpm.

**Claude Code**:

```bash
claude mcp add orither -- ~/Applications/Orither-x86_64.AppImage --mcp
```

**Demido Studio**:

```bash
demido tools mcp add orither "/usr/bin/orither --mcp"
```

Demido runs every MCP server in its sandbox, which does not show it Orither's socket yet,
so for now the tools answer that they cannot find Orither. [docs/architecture.md](docs/architecture.md#in-demido-studios-sandbox)
says what Demido needs for it.

**Any other AI tool**: an MCP server on standard input and output, with that command.

Orither must be running. Before anything that acts, such as calling, answering, opening an
app or deleting a file, Orither shows "An AI tool wants to …" and waits: **Allow once**,
**Always allow** or **Deny**. Reading is allowed unless you choose otherwise. Settings lets
you choose for each tool, and lists what AI tools did. An AI tool can never link or unlink a
phone, set one up over USB, or change these settings.

## How the devices reach each other

Orither picks the best way by itself, in this order:

| Route | When |
| --- | --- |
| **USB cable** | The phone is plugged in, with USB debugging on. The fastest, and the steadiest. |
| **Local network** | Both devices are on the same network. The fastest without a cable. |
| **Bluetooth** | The devices are near each other and no network connects them. |
| **Internet** | A direct connection across the internet. |
| **Relay** | The last resort when no direct connection can be made. |

An internet path under 30 ms is preferred over Bluetooth, because Bluetooth
carries only about 0.5 Mbit/s. Everything is encrypted end to end on every route.
The relays are the public ones run by n0, the makers of
[iroh](https://www.iroh.computer). They cannot read the traffic, but they do see
that two devices are talking and from which addresses.

## Status

Orither has not been tried on many phones yet. It has been tested on a Xiaomi POCO F7
on Android 16 with a Linux computer running KDE Plasma. Setup by cable and the main features
were also tried on emulators with Android 10, 13, 16 and 17 and a Linux computer,
and with Android 16 and a Windows 11 virtual machine.

**Windows** has nearly everything Linux has: setup over USB, the screen, apps in
windows of their own (each with its own taskbar button and a Start-menu
shortcut), messages, WhatsApp, notifications that open on a click and close
with the phone, the clipboard, photos, files, calls with their sound, the phone
as a trackpad and keyboard, the computer's screens on the phone, and the system's
light or dark mode and accent colour. What differs, since a sound device of
Orither's own would need a signed driver that it does not have:

- the phone as a speaker plays a copy of everything the computer plays, and the
  computer keeps playing too;
- the phone's microphone goes through a virtual sound cable, such as VB-CABLE,
  that you install yourself. Programs then record from the cable;
- the phone's camera is a webcam for browsers and other 64-bit programs that look for
  cameras through DirectShow. Windows' own Camera app does not see it. It has not been
  tried with a real phone, nor in Discord, Zoom or Teams.

Not on Windows yet: the phone as a second screen, and the Bluetooth route between the
devices.

Windows asks once whether Orither may use the network: choose **Allow**. An account
without administrator rights is blocked whatever it answers, and Settings then offers
to let phones in, which asks for an administrator's password once.

**Known limits**

- **Phone restarts:** the helper only starts again when the phone is on a Wi-Fi
  network where you allowed it. Without one it needs the cable, and on Android 10
  always. Restarts were tried on emulators, where it was back within half a minute
  of the PIN on a quiet computer, not yet on a real phone, nor after more than a
  week without the cable.
- **Local network route:** not yet tested on a real network, because the test
  router keeps Wi-Fi devices apart.
- **Bluetooth:** Linux only, and the phone's address is learned from the helper,
  so the helper must have run once. At 0.5 Mbit/s it suits messages and small
  files. The speaker's raw audio does not fit, and the screen drops to a low
  quality. After a link, the phone lists the computer among its Bluetooth devices
  until the next link.
- **WhatsApp:** Orither's own client has chats, pictures, albums, unread counts,
  pinned, archived and muted chats, replies, reactions, polls to vote in, photos,
  videos, stickers and voice messages, sent and received, editing, deleting,
  forwarding, read receipts (which can be turned off) and its own notifications.
  Calls and status are left to the phone. WhatsApp sends a chat's history once, when
  Orither links; older messages are asked of the phone. It has been tried on Linux,
  with the AppImage's libraries too, and on Windows against a stand-in for WhatsApp
  only, never with a real account. Linking it is at your own risk: WhatsApp's terms
  name unofficial apps among the things that can get an account banned. Orither is
  not affiliated with WhatsApp.
- **WhatsApp Web**, chosen instead, is WhatsApp's own site, shown unchanged, and is
  linked like any WhatsApp Web, from **Linked devices** on the phone. On Windows it
  keeps WhatsApp's own colours, since its browser engine takes no user style sheet.
  A click on the phone's notification finds the chat through WhatsApp Web's own
  notification for it, or by phone number, and otherwise opens on the chat list.
  The chats on the home board start when notification access is granted.
- **Notifications:** need the same notification access as WhatsApp. They have
  been tested with a stand-in notification server and a test app, not yet with
  Plasma's or GNOME's own. A click on one whose app has a window already opens it
  there, and brings the window to the front on Windows only. There, clearing one
  from the notification centre does not clear it on the phone (Windows only tells
  Store apps).
- **SMS:** read by the phone's helper. While it does not run, only the texts that
  arrive meanwhile show. A new text reaches the computer when the phone's SMS app
  shows its notification, or, with the helper, within half a minute. An answer from
  the computer goes through that notification, so it works while the notification is
  there, and after you read it on the computer. Group texts, and texts from two contacts with the same name, can only be
  answered on the phone. Answering was tried with Google Messages only. RCS messages
  are not in Android's SMS store, so they do not show up.
- **Camera:** needs the `v4l2loopback` kernel module on Linux. The first time,
  **Set up** beside the camera asks for your password once and makes it load at
  every start, so there is no command to type. If another program, such as OBS,
  loaded the module first, the camera appears after the next restart. The phone's
  camera only turns on while a program uses the webcam,
  which needs `v4l2loopback` 0.13 or newer. With an older one, the phone's camera
  stays on the whole time the camera is switched on in Orither. With the phone
  upright, the webcam shows all of the picture, with black at its sides. The first time a
  phone is used, its picture can be cut or edged with black until the program
  starts the webcam again.
- **Calls:** a call's sound comes to the computer over Orither's link, which
  needs the phone's helper running. Without it, or while the devices only reach
  each other over Bluetooth, the sound stays on the phone, unless a Linux
  computer is paired with the phone and takes the call the way a car or a
  headset does. The other side of a video call still sees the
  phone's camera, not the computer's. Answering an app's call relies on its
  notification's buttons. Not yet tried with a real call.
- **Trackpad and keyboard:** Linux through the desktop's remote control
  permission, which the computer asks for once. KDE only gives it on Wayland,
  not on X11. Typing uses the computer's keyboard layout, so characters it lacks
  are skipped. On Windows it works without asking, but cannot reach programs
  running as administrator. There a pinch zooms the program under the pointer,
  as two fingers on a touch screen do. Elsewhere Zoom uses the desktop's own
  magnifier: KWin's Zoom effect on KDE and the magnifier on GNOME. On KDE it
  follows the fingers smoothly where your programs may write `/dev/uinput`
  (Steam's udev rules allow it, for one), and zooms in steps elsewhere.
- **Second screen and the computer's screens:** on Linux through the desktop's
  screen sharing, which asks once on the computer (twice for the screens: their
  sharing, and control). The second screen is Linux only so far, and needs KDE
  Plasma 6 or GNOME. KDE gives neither on X11, only on Wayland. Both were tried
  in a nested KDE session with the Android emulator, not yet on a real phone;
  the AppImage carries only the H.264 encoders of the system it is built on. On
  Windows, Orither itself asks before a phone sees the screens, and marks its
  icon beside the clock while one does.
- **Xiaomi phones:** HyperOS may stop Orither in the background unless **Autostart**
  is on. The app shows a shortcut to that setting on these phones.
- **Language:** Orither speaks English only, for now. Its website speaks ten languages.
- **Also untested:** viewing a locked phone, and pasting copied files into a file
  manager.

## Requirements

**Phone:** Android 10 or newer, 64-bit ARM.

**Computer:** Windows 10 or 11, or 64-bit Linux with WebKitGTK 4.1 (Ubuntu
22.04, Fedora 36 or newer, and their peers). Orither carries Android's `adb`.
On Linux, the phone's speaker, microphone and camera need PulseAudio or PipeWire
(`pactl`), BlueZ, and `v4l2loopback`, and programs such as Discord find the camera only
with PipeWire's `pw-cli`; the packages bring or recommend all but `v4l2loopback`. Some Windows computers need the phone maker's USB driver for USB debugging
(Samsung's, for example); most phones work without one.

## Building

The desktop app needs Rust, Node.js with pnpm, and the
[Tauri prerequisites](https://tauri.app/start/prerequisites/). Installing `nasm`
is optional and makes video decoding faster.

```bash
cd desktop
pnpm install
pnpm tauri dev
```

Installers land in `target/release/bundle`. They carry Android's `adb`, which a
script fetches first (pinned and checked):

```bash
node ../scripts/fetch-adb.mjs linux
```

```bash
pnpm tauri build --bundles deb,rpm,appimage --config src-tauri/adb.linux.conf.json
```

An AppImage for other computers also needs `--config src-tauri/x11.linux.conf.json`, on Ubuntu with
`libxkbcommon-x11-0` installed: without it the phone's windows may not open on X11.

On Windows, `fetch-adb.mjs windows` and `--bundles nsis --config
src-tauri/adb.windows.conf.json` make the installer. The phone's camera there is
a DLL of its own: build it with `cargo build --release -p orither-camera --lib`
and `RUSTFLAGS=-Ctarget-feature=+crt-static`, copy `orither_camera.dll` to
`src-tauri/camera/`, and add `--config src-tauri/camera.windows.conf.json`.

Orither's own WhatsApp client needs its helper, a program of its own in
`helpers/whatsapp`. The release workflow builds it and the installers carry it
beside Orither (`--config src-tauri/sidecar.conf.json`, after copying it to
`src-tauri/binaries/orither-whatsapp-<target triple>`). For a development build:

```bash
cargo build --manifest-path ../helpers/whatsapp/Cargo.toml
```

On rolling distributions, `linuxdeploy` can fail while stripping the AppImage's
libraries. Setting `NO_STRIP=true` for that command gets past it. The AppImage
carries GStreamer's plugins, for sound and video in WhatsApp Web, so the
machine that builds it needs them installed.

`pnpm dev` runs the UI alone in a browser, against a pretend phone. The WhatsApp
page is as a new person has it; `?wa=native` shows Orither's own client with made-up
chats, `?wa=link` its linking, and `?wa=web` WhatsApp Web chosen instead.
A development build started with `ORITHER_DEV_WHATSAPP=stand-in` runs the client
against a stand-in for its helper, which links at once and has made-up chats.

The Android app also needs the Android SDK with NDK 30.0.16248370, and
[cargo-ndk](https://github.com/bbqsrc/cargo-ndk). Gradle builds the Rust side.

```bash
rustup target add aarch64-linux-android
```

```bash
cargo install cargo-ndk
```

```bash
cd android
./gradlew :app:assembleFullDebug
adb install -r app/build/outputs/apk/full/debug/app-full-debug.apk
```

The website is a project of its own, see [website/README.md](website/README.md):

```bash
cd website
pnpm install
pnpm dev
```

Tests:

```bash
cargo test -p orither-link -p orither-viewer -p orither-monitor -p orither-camera -p orither-desktop
```

```bash
cd desktop
pnpm exec tsc --noEmit
pnpm test
```

```bash
node --test "scripts/*.test.mjs"
```

```bash
cargo clippy --manifest-path helpers/whatsapp/Cargo.toml
```

## Releasing

Every push and pull request is checked on Linux, Windows and Android by
[CI](.github/workflows/ci.yml). A release is one command:

```bash
node scripts/release.mjs 0.2.0
```

It sets the version everywhere, commits, tags `v0.2.0` and pushes. GitHub
Actions then builds the Windows installer, the AppImage, the .deb, the .rpm and
the Android app, signs them, and publishes them as a release with the update
manifest installed copies read. [docs/releasing.md](docs/releasing.md) has the
details, pre-releases, and the signing keys.

The website goes online by itself when it changes on `main`
([website.yml](.github/workflows/website.yml)). Its download buttons always lead to the
newest release.

## Project layout

```
crates/orither-link     The encrypted link: identity, pairing, routes, sessions
crates/orither-viewer   The window that decodes a phone screen and takes input
crates/orither-monitor  The phone as another monitor, and the computer's screens for the phone
crates/orither-camera   The phone's camera as a webcam on Windows
crates/orither-ffi      The link, as the Android app calls it
helpers/whatsapp        The helper behind Orither's own WhatsApp client
scripts                 Versions and releases, see docs/releasing.md
tools/testbed           An Android emulator, an isolated Linux session and a Windows VM, see docs/testing.md
brand                   The logo, its colours and the files to download, see brand/README.md
website                 The website and its film, see website/README.md
desktop/src             The UI: React, with one folder per feature
desktop/src-tauri       The desktop app: Tauri, with one module per feature
android                 The Android app: Compose, with one package per feature
android/.../engine      The helper that runs on the phone as the shell user
```

[docs/architecture.md](docs/architecture.md) explains how it all fits together.

## Adding a feature

The link knows nothing about features, so a new one needs no change to it.
Everything is addressed by a feature name and a method.

**On the phone**, write a `Feature` and list it in `Features.install`
([Features.kt](android/app/src/main/java/dev/orither/feature/Features.kt)):

```kotlin
class Torch(private val context: Context) : Feature {
    override val id = "torch"

    override suspend fun call(method: String, body: JsonElement, peer: String): JsonElement =
        when (method) {
            "toggle" -> toggle()
            else -> super.call(method, body, peer)
        }
}
```

**In the UI**, add a folder that exports a `Feature` and list it in
[features/index.ts](desktop/src/features/index.ts). A feature with `tab: true`
gets a row in the sidebar and a page of its own:

```tsx
export const torch: Feature = { id: "torch", title: "Torch", icon: Flashlight, Page, tab: true };
```

`call("torch", "toggle")` reaches the phone in focus from any component, and
`useNotice("torch", "changed", handler)` hears from it. Pass a phone's id to
reach another one, and `{ everyPhone: true }` to hear from all of them.

**On the computer**, you only need Rust when the computer itself has to do
something. Write a `Feature` and list it in `Features::install`
([features/mod.rs](desktop/src-tauri/src/features/mod.rs)). Whatever it does not
handle passes straight through to the phone.

**For AI tools**, add a tool to the catalogue
([agents/catalogue.rs](desktop/src-tauri/src/agents/catalogue.rs)): its arguments, whether
it reads or acts, and the calls it makes.

## Licence

Orither is free software, licensed under the
[GNU General Public License, version 3](LICENSE) or (at your option) any later
version. Version 0.1.0 was released under the Apache License 2.0, and stays
available under it.

Orither ships the scrcpy server (Apache License 2.0) with two small changes of its own,
in [android/scrcpy](android/scrcpy): the video's bit rate follows the link, and an app's
display keeps the shape of its window and can have the phone's own density. It ships
OpenH264 (BSD) and other works too, see [NOTICE](NOTICE).

OpenH264 is compiled from source here, so Cisco's patent licence, which covers
only the binaries Cisco itself publishes, does not extend to these builds. Check
what that means where you plan to distribute binaries.
