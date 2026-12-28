---
name: Orither
description: A quiet window of the desktop's own, with a sidebar, plain lists, and one search that opens anything on the phone.
colors:
  background: "#171717"
  island: "#1c1c1c"
  card: "#202020"
  control: "#252525"
  hover: "#2c2c2c"
  float: "#252525"
  edge: "#2e2e2e"
  text: "#ebebeb"
  text-dim: "#a0a0a0"
  accent: "#3ddc84"
  accent-contrast: "#062012"
  danger: "#ef6b6f"
  danger-fill: "#c5383d"
  positive: "#3ddc84"
  light-background: "#f3f3f3"
  light-island: "#f9f9f9"
  light-card: "#fdfdfd"
  light-control: "#ffffff"
  light-hover: "#ededed"
  light-float: "#ffffff"
  light-edge: "#dcdcdc"
  light-text: "#1b1b1b"
  light-text-dim: "#5c5c5c"
  light-accent: "#136f3d"
  light-accent-contrast: "#ffffff"
  light-positive: "#136f3d"
typography:
  large:
    fontFamily: "system-ui, sans-serif"
    fontSize: "1.75rem"
    fontWeight: 600
    lineHeight: 1.25
  title:
    fontFamily: "system-ui, sans-serif"
    fontSize: "1.25rem"
    fontWeight: 600
    lineHeight: 1.3
  heading:
    fontFamily: "system-ui, sans-serif"
    fontSize: "0.9375rem"
    fontWeight: 600
    lineHeight: 1.35
  body:
    fontFamily: "system-ui, sans-serif"
    fontSize: "0.875rem"
    fontWeight: 400
  small:
    fontFamily: "system-ui, sans-serif"
    fontSize: "0.8125rem"
    fontWeight: 400
  meta:
    fontFamily: "system-ui, sans-serif"
    fontSize: "0.75rem"
    fontWeight: 400
    fontFeature: "tnum"
rounded:
  control: "6px"
  row: "6px"
  card: "8px"
  pane: "12px"
spacing:
  xs: "4px"
  sm: "8px"
  md: "12px"
  lg: "24px"
components:
  sidebar:
    backgroundColor: "{colors.island}"
    rounded: "{rounded.pane}"
    width: "14rem"
  button:
    textColor: "{colors.text}"
    rounded: "{rounded.control}"
    height: "2rem"
    padding: "0 12px"
  button-primary:
    backgroundColor: "{colors.accent}"
    textColor: "{colors.accent-contrast}"
    rounded: "{rounded.control}"
    height: "2rem"
    padding: "0 12px"
  button-danger:
    backgroundColor: "{colors.danger-fill}"
    textColor: "#ffffff"
    rounded: "{rounded.control}"
    height: "2rem"
    padding: "0 12px"
  row:
    rounded: "{rounded.row}"
    height: "3.25rem"
    padding: "6px 10px"
  settings-row:
    height: "3rem"
    padding: "9px 14px"
  popover:
    rounded: "{rounded.card}"
  toast:
    rounded: "{rounded.card}"
    padding: "8px 8px 8px 14px"
---

# Design System: Orither

## Overview

A person opens this window for five seconds: to open a phone app, answer somebody, copy a code or take a photo. It should feel like a part of the system made by a careful company: quiet, exact, fast. The windows to measure it against are the system's own (Windows 11 Settings, KDE System Settings, GNOME Settings, Finder), not web dashboards.

Three things carry it:

- **Search is the signature.** Open the window, type three letters, press Enter, and the phone's app is a window on the computer.
- **The desktop's own colours.** Light or dark, with any accent, and always readable.
- **Quiet layers.** Columns are islands on the background, groups are cards, and lists have no boxes of their own. Nothing decorates.

The tokens and shared parts are in `desktop/src/ui/app.css` and `ui/kit.tsx`, the colours in `core/palette.ts` and `core/colors.ts`, motion in `desktop/src/ui/motion.css`, and in `core/motion.ts` for what code moves.

## Colours

Neutral greys in layers, each a little lighter than the one it lies on, and one accent. Nothing is darker than #171717.

| Layer | Token | What it is |
| --- | --- | --- |
| Background | `--bg` | The window. Pages lie on it directly. |
| Island | `--surface` | The columns beside a page: the sidebar, lists, the categories of Settings. |
| Card | `--group` | Groups of settings, notices, bubbles. |
| Control | `--surface-2` | Buttons, fields, choices. |
| Float | `--raised` | Menus, dialogs, toasts. |

Islands, cards and what floats have an edge of one pixel (`--line`), which does more to tell them apart than their fill.

**The desktop's own colours come first.** `theme.rs` reads them (docs/architecture.md, "Theme") and `core/palette.ts` makes the layers: the desktop's window colour is the background, its view colour the islands, its button colour the controls. A hint of colour in a scheme's greys stays, for that is the point of following it. Where a scheme has the layers in another order, the background stays and the others are made from it. The values above are for a desktop that reports none.

Whatever the desktop's colours are, they stay readable:

- **Text and dim text** reach 4.5:1 on every layer.
- **Accent ink** (`--accent-ink`, the accent as text, icons and focus rings) does too. It gets darker or lighter in its own hue, never greyer.
- **Edges of controls** (`--edge`: fields, switches, selects) reach 3:1. In a high-contrast scheme all edges do.
- **Text on the accent** is the desktop's own if it reaches 4.5:1, otherwise near-black or white, whichever is clearer.
- **Danger** for text reaches 4.5:1. Danger as a fill (`--danger-fill`) always carries white.

`--positive` is for the dot that says a phone is connected, and nothing else.

**The accent** is for the one main action of a view, the mark beside what is selected, focus, links, and what is on. It never decorates, and never tints a large area. A switch that is on, a tick and a checkbox use accent ink with the background's colour on it, so the knob shows on any accent, in light and in dark.

## Type

The desktop's UI font at five sizes: page title, heading, body, small (secondary lines) and meta (times and counts). Linking a phone is read from an arm's length, by somebody who holds the phone, so its type and drawings grow with the window (`setup.css`). Three weights: 400, 500 and 600. No uppercase labels. Numbers that change or line up are tabular (`.num`). A phone number is always written as "+39 333 123 4567" (`features/calls/number.ts`), and copied without the spaces.

All sizes are in rem, and so are the widths of what holds text (sidebar, categories, dialler), so the window still works with text at 150%.

## Layout

The **sidebar** and other columns are islands on the background, with rounded corners and the same gap around each: 8px, or 4px in a narrow window. The **page** lies on the background itself.

- The sidebar is 14rem wide: the phone at the top (name, how it is reached, battery; a click lists every phone), search, the pages, and Settings at the bottom. Unread counts are plain numbers at the end of a row. Below 960px, or when the person collapses it, it is a rail of icons, with a dot for unread and the names beside it on hover. Its edge bulges around the page that is open, as the bar of the phone's app does, and the bulge glides to the next one (`ui/rail.ts`). Opening and closing it is one glide, and the page goes along.
- The **page header** is one line: the way back, the title, and the page's tools at the right. It wraps only when nothing else helps.
- **Back** goes to where the person was, pages inside a page included, and to where the list was scrolled to. Alt+Left and the mouse's button do the same, forward likewise. A right click on it lists the places before. There is no second way back beside it. With nothing before it, it is there and grey: nothing beside it moves.
- **A large screen** shows more beside each other, never the same thing stretched: Home has its apps as a third column, Calls shows the recent ones and the people at once, clips and people go into columns. Words stay as wide as one reads across, and next to the menu they came from.
- Pages with a list and a detail put the list at the left, 300px (240px in a narrow window). In a list of chats nothing is open until the person opens it, since that marks it as read. The list is one stop for Tab (`ui/useRows.ts`): the arrows walk it, Enter opens, Escape leads back to the row.
- **Home** has the search field, the most used apps as a grid, then Notifications and Chats as two plain columns. A chat says whether it is WhatsApp's or a text. The sidebar's search is quieter here, since the page has its own, and puts the cursor into that one. It stays, so nothing moves from page to page. With nothing new, more apps take the columns' place.
- **Settings** has its categories at the left, with a search over every setting, and one category beside it, at most 44rem wide.

The window goes down to 720 by 520.

## Shape and depth

Corners are 6px on controls, rows and menu items, 8px on cards, 12px on islands, dialogs and whatever floats. Circles are people and phones; app icons keep their own shape and stand on nothing. A square one is drawn smaller, by the rule of Android's launchers (`ui/iconSize.ts`), so that it looks as large as the round ones beside it. Only what floats has a shadow (`--shadow-float`). What rests has an edge and none.

## Parts

- **Buttons** are 2rem tall: neutral by default, one primary per view, danger for what cannot be undone, quiet for what is offered but not pushed. Large (2.5rem) is for the one action of a linking step.
- **Switches, selects, fields** have an edge at 3:1. A **segmented control** is for two or three choices that fit on a line. It is a radio group: the arrows move it.
- **Rows** (people, messages, notifications) are 3.25rem tall: picture, name, a time at the end, one dim line below. In a chat with something unread that line is in the text colour, and ends with how much waits (`ui/Unread.tsx`): the number on the accent, grey for a muted chat, a dot for one that was only marked. It is the same in every list of chats.
- **Settings rows** sit in a group with one fill and hairlines between them: a label, at most a line or two that says what the setting does, the control at the right. Categories have icons; rows never do.
- **Menus** open under what was clicked, or at the pointer on a right click, take the arrows, Home and End, and give the focus back. There is one (`ui/Menu.tsx`), also for right clicks: a thing says what can be done with it with `menuOf`, and fields, selected words and empty places have theirs from `ui/anywhere.ts`. The system's own never shows.
- **The pointer is a hand** over whatever a click does something to, by one rule in `app.css`, and nowhere else.
- **Dialogs** are for questions. Destructive ones start on the safe answer. An AI tool's question starts on no answer, so a key pressed by accident allows nothing.
- **Toasts** sit at the bottom, at most three. **Notices** are one calm line on the page, with at most one button.
- **Calls** take a bar along the bottom of the page, on every page. It never covers anything.
- **Key names** show quietly at the right, where a key does the same.

WhatsApp Web is a view of its own that the system draws over the page. Everything that floats carries the class `popover`, which hides that view while it is open; toasts and calls take room of their own there.

## What a phone allows

A phone can have a lot switched off, and nobody presses fourteen buttons. So the phone's page in Settings, and the list after linking, show one row for each switch on the phone, with everything that switch turns on (`core/switches.ts`). One main button, **Turn these on**, goes through them in order: the phone shows a switch, the row here stands out, and once it is on the next one comes. Each can be skipped, and each row has a quiet button of its own. What only a cable turns on is one row of its own, "Plug it in once to turn on the rest", with the button that opens the linking page, and is left out of the walk. What works is a list with quiet ticks.

Names are the phone's own ("Touch", "Second screen", "Send apps to this computer"), so that a person who reads one here finds it there. Where the two do different things, the name says which ("Open the phone's apps here").

## Search

Ctrl+K anywhere, or just typing on Home. Results come in groups: apps, people, chats, settings, actions. The first is always selected. Enter opens an app in a window here, Alt+Enter on the phone.

`features/search/rank.ts` ranks: the start of a name above the start of a word, above initials ("gm" finds Google Maps), above letters in order. Accents and case do not count. What was opened recently and often breaks ties.

## Linking

One way: plug the phone in. The window follows what the phone does, and nothing is clicked on the computer that it can see for itself.

- **The title stands in the same place in every step**, at the top, with the drawing and the words below or beside it. Between steps only what is under it changes. Where a window is too low, the drawing of the cable gets smaller before anything scrolls.
- **The way to USB debugging** is one screen with one to three numbered steps, each with a drawing of the phone and a few words in the phone's language. It goes on by itself. A step grows when pressed, and says where else to look.
- **The phone's questions** are drawn as the dialogs they are, in the place where that phone shows them, with the button to press standing out.
- **Before the setup starts** it lists everything it will turn on. Rows that need the same Android switch are one block with one sentence.
- **The setup and its end share one frame.** Rows tick where they stand, one after another, while the drawn computer fills with the phone's apps. Then: the phone's name, what works now, and one button, "Start using Orither". While it runs, "Stop" is the only way out, and what is on stays on.
- **What the end says must be true for this phone now.** "Without the cable" shows only when the phone has another way to the computer.

The drawings (`features/setup/Drawing.tsx`) are plain outlines in the window's own colours. Only the cable, and what to press, have the accent.

## Motion

The window answers: what is pressed gives, what comes comes from somewhere, what goes goes somewhere, and what is around it closes up. Nothing is there for show, and nothing holds up a click.

- **One place for all of it**, `ui/motion.css`: 120ms for a press, a hover and what leaves, 180ms for menus, pages and dialogs, 220ms for what travels, 320ms at most for what is large. Three curves: out, in and out, and one that settles like a spring.
- **Pages** come in from the side they are on: from the right going into something, from the left coming back, from below otherwise. A list that fills late does it row by row, seven at most. One that was there already just stands there.
- **Lists that change** (notifications, chats, clips) are moved by code, with `listed` of `core/motion.ts`.
- **Numbers and short words that change** roll over (`ui/Changes.tsx`). What is chosen in a list or a switch glides to what is chosen next (`ui/Glider.tsx`).
- **The search is instant.** So is anything done a hundred times a day.
- Only `transform`, `opacity` and `clip-path` move, so that a slow computer keeps up.
- Nothing moves by itself, apart from the spinner of something pending, the light over the place of something that loads, a phone that rings, and the mark while the window starts.
- With reduced motion only fades are left. The light over what loads stands still, and so does the mark.

The built app writes `220ms` as `.22s`. A script that needs a duration asks `ui/tokens.ts`.

### The splash

A cold start shows the mark, on the very colour the window has, from its first picture until there is something to show. It is one gesture of about 900ms: the ring is there, the dot comes round and settles in its gap, a thin wave leaves. What takes longer sends the dot round and round, with a rest at its place. Then the mark grows a little and fades with its ground, in 280ms, and the window under it can be used from the first moment of that.

- It is all in `index.html`, so that it is there before the app is. `start.ts` runs the app once the mark moves, so that no part of its way is lost, and `ui/splash.ts` lets it go.
- The mark is in the accent, if `theme.rs` knows it before the first picture, made clear enough to be seen on the window's colour. If not, it is Orither's green. It never changes while it shows.
- It is there once for each start. A window that was only hidden, or a page that is loaded again, comes without it.
- It never stands before an error: what went wrong shows as soon as it is known.

## States

Every page has all of them:

- **Loading**: nothing for 300ms, then a skeleton in the shape of what comes (`ui/Skeleton.tsx`). It has the same elements and classes as the real thing, with bones where pictures and words will be, so nothing moves when that is there. A list keeps the room of its scrollbar, whether it has one or not. One light passes over all of it, by one clock for the whole page, and one skeleton that follows another goes on where that one was. Where there is more than fits, it fades out towards the end. A picture that comes later than what it is on fades in over its place (`ui/late.ts`). A spinner is only for something pending that has no shape: a button at work, a video that catches up. A switch does not show as off, or a list as empty, before that is known.
- **Empty**: one sentence that says what will show here.
- **Phone away**: what it had, dimmed. Where there was nothing yet, one sentence says that it shows once the phone is back.
- **Off on the phone**: what is lost, and the one button that turns it on. What the person switched off there is said once, with no warning and no push.
- **Error**: what went wrong, in words, and "Try again".

## Words

Plain, short, second person, sentence case. Say what the person gets, not how it works. A button says what happens. The same word for the same thing: **link** for the one-time act, **connected** for the live state, **computer**, **phone**, **turn on**. No exclamation marks, no "please", no "simply", and never "engine", "helper", "adb", "shell" or "relay".

## The phone app

The same language as the window, in Material 3: the same greys, the same words for the same things, light and dark after the phone. It is opened for ten seconds, standing up, with one thumb.

**Colours.** The greys are Orither's own on every phone (`ui/Theme.kt`): `#171717` for the page, `#202020` for cards and the bar, an edge around each layer. The accent is the phone's (Android 12 and later), and the green before that. It marks the main button, what is on, and the page the person is on, nothing else.

**Four pages and a bar.** Home, Control, Send, Settings, next to each other: a tap or a swipe leads from one to the next, and Back leads Home. The bar has the colour of a card. Its edge rises over the page the person is on, and that bump is all that moves:

- It goes along with the finger. Left and right foot are springs of their own, the front one stiffer, so the bump stretches as it leaves and gathers as it arrives, in about half a second. A tap in the middle of it turns it round from where it is.
- The icon rises into the bump as it comes by, and changes colour exactly where the disc covers it.
- One tick of the phone when the page changes, and none on the way there.
- From 600dp of width, or under 480dp of height, the same bar stands at the side.

**Home** answers three questions, in this order: is my computer there, what is it doing with my phone right now (only while it does something, each with Stop), and what can I do. Below them stands what the computer may use, as one line while all is well. A thing to put right is one row with one button.

- **It is there at once.** Home draws from what the phone knew the last time, says "Connecting…", and nothing on it moves when the computer comes.
- **No sentence without a source.** "Check the connection" says only what the phone or the link knows for certain. When neither knows, it says so, and what helps most often.

**The start** is Android's own splash, on the grey of the page: the dot comes in and settles at the ring, as when a computer is linked, and the mark goes as soon as there is something to see behind it. Nothing waits for it to arrive. It belongs to the app itself, not to the sheets that come up over another app. **What is still on its way** has its skeleton after 300ms, as large as what comes, so that nothing moves: the computers in a sheet, a photo that opens to be cropped, a screen of the computer. Home never needs one.

**Control** is a trackpad that works at the first touch. **Send** has the three things people send, and what arrived. **Settings** has the rest; the words for how it works inside ("Orither's helper", "USB debugging") are on its page "Advanced" and nowhere else.

**A phone without a computer** shows one thing: plug it into your computer. All the steps are on the computer's screen, where the person is looking.

**The guide** turns on what the cable could not. It offers the cable first, when that is the shorter way. Then one screen for each switch: what the person gets, a drawing of the very switch on this maker's phone, one line that says what to do, one button. It names a switch the way this phone does, in the phone's language and in quotation marks, and comes back in front by itself once the switch is on. "Not now" is always there, and is remembered. Before the accessibility switch it says what a computer can do with it and what not, true for this version of Android, with a warning for whoever was called and told to do this.

**Sizes.** Everything works from 360dp of width to a tablet, at 200% text, and mirrored for languages from right to left. With large text, tiles go into two columns, a row's button comes under its words, and the rail gets wider. Two columns from 640dp. Every target is 48dp or more. With Android's animations off everything is in its new place at once, without a fade; only a finger still moves the pages.

## Checking a change

Run the UI alone with a pretend phone (docs/testing.md, "The window without a phone") and look at it at 1240 by 820 and at 720 by 520, dark (`?dark`), light (`?light`) and with other desktops' colours (`?pink`, `?scheme=breeze-light`), crowded (`?many`), away (`?away`) and empty (`?empty`), and with text at 150%.

Look at the phone app in any state with its stand-in phone (docs/testing.md, "The phone's screens, in any state"), and run its screen tests, which check names, contrast and target sizes on an emulator.
