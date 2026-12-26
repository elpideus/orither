# Product

<!-- impeccable:product-schema 1 -->

## Platform

adaptive

The desktop app is a Tauri window (React UI) that should feel at home on the Linux or Windows desktop it runs on; the phone app is native Android (Jetpack Compose).

## Users

One person and their own phones. They link one or more of their phones (for example a personal and a work phone) to their computer, keep one in focus, and switch quickly. Orither is meant for many such people, not only its author.

## Product Purpose

Orither puts the phone on the computer: messages, WhatsApp, notifications, calls, apps, screen, photos, files, clipboard, and the phone's microphone, speaker and camera, at home or across the world. It is an open source alternative to Phone Link and KDE Connect. Success is that the person stops reaching for the phone while at the computer.

Later, not yet: computers linked with each other (a laptop as a second screen, or to control the main computer from bed, and one day to play on it from afar), and phones with each other. What is built until then keeps that possible, see [docs/architecture.md](docs/architecture.md#computers-with-computers-phones-with-phones).

## Positioning

Phone apps open as windows of their own on the computer (Integrated Mode), with their own icon and name, and a running app can be handed from the phone to the computer and back. The link survives restarts and network changes and picks the best route by itself (local network, Bluetooth, internet, relay), end to end encrypted.

## Operating Context

The desktop app lives in the tray and is opened many times a day for a few seconds at a time (open an app, answer something, copy a code), and sometimes for long sessions (WhatsApp, browsing photos). The phone app is opened rarely, to link a computer, allow access, or use the phone as a trackpad and keyboard for the computer.

Most used, in order: apps in Integrated Mode, WhatsApp, calls and notifications, clipboard, photos and videos.

## Capabilities and Constraints

- Linking over a USB cable, once, which also installs the phone's app and turns everything on. There is no other way to link, and phones linked before stay linked. Several phones per computer.
- One search for the phone's apps, people, chats, settings and actions (Ctrl+K, or typing on Home).
- Features: SMS (read, one-time codes), WhatsApp Web by default (WhatsApp's own site inside Orither, styled only with a CSS user style sheet; never scripted), or, opt-in after a ban-risk warning and a tick box, Orither's own WhatsApp client (a linked device through the `orither-whatsapp` helper, chats drawn in Orither's own UI; WhatsApp Web never starts while it is on), notifications (click opens the app in a window), calls (answer and place cellular and app calls, audio through the computer as a Bluetooth hands-free device), apps and Integrated Mode, Send to computer, screen mirroring and control, gallery, files, clipboard sync, phone microphone/speaker/camera as computer devices, phone as trackpad and keyboard for the computer.
- A helper (engine) runs on the phone as the shell user; it needs a USB connection with USB debugging once, and is restarted over Wi-Fi after phone restarts.
- Linux (KDE Plasma first) is the tested desktop; Windows is configured but untested.
- Not affiliated with WhatsApp; WhatsApp's logo is never used as Orither's.

## Brand Commitments

- Name: Orither. Mark: a ring with a smaller device in orbit (`desktop/src/ui/Logo.tsx`).
- Colours follow the desktop fully: surfaces, text and accent come from the desktop theme (KDE's scheme, named GTK colours, the GTK theme, the XDG portal, or Windows' settings), light or dark, and change with it. The accent, dim text and edges are moved only as far as it takes to read them. When nothing is known, Orither's own neutral greys (#171717 is the darkest) and the icon's green, dark or light (DESIGN.md).
- The phone app mirrors the desktop's language.
- Voice: plain, short, second person, no hype, no exclamation marks. DESIGN.md has the words to use and to avoid.

## Evidence on Hand

- Real feature set and copy in README.md and docs/architecture.md.
- No testimonials, user counts or benchmarks exist; do not invent them.

## Product Principles

1. The computer is where the phone's things open, not a remote control for the phone.
2. Fast in, fast out: the frequent jobs (open an app, answer, copy a code) take one click, or three letters and Enter, from wherever the window opens.
3. Belongs to the desktop: native colours, native behaviour, nothing that looks like a website inside a window.
4. Private by construction: say plainly what each permission enables, and never surprise the person.
5. One phone in focus at a time, every phone reachable in one move.

## Accessibility & Inclusion

Keyboard reachable throughout, reduced motion honoured, contrast at least 4.5:1 for text and 3:1 for the edges of controls with any desktop colours, light or dark, and usable with text at 150%.
