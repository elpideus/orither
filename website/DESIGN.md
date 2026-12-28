# Orither's website

What the site is, and the rules it keeps. The mark's own motion is part of the brand (`brand/`).

## Concept

- **Idea:** a phone lies face down on a dark desk and buzzes, and the page asks you not to pick it up.
- **Metaphor:** a desk at night. The phone's light is the only light, until the computer's comes on.
- **Signature:** the phone itself. Lift it and its light spills over the desk and the headline; let go and it drops with a ripple. The page counts how often you gave in.
- **Emotion:** the small itch of an unread message, then relief.
- **Motion verb:** *land*. Light travels, arrives, and sends a ring out from where it touched. It is what the mark does: a dot on its way round a ring.
- **Screenshot:** "Don't pick it up." with coral light leaking over the type from under the phone.

The visitor learns what Orither is only when the light reaches the computer. Up to there the page speaks about them, not about a program. The page's title, description and first link still say it plainly, for whoever arrives in a hurry or by search.

## Story

| # | Part | Says | Layout |
| --- | --- | --- | --- |
| | Gate | Last night, 23:47. Play Memory | The logo's ring fills as the page loads, then it is the button |
| 0 | Desk | Don't pick it up. / touch: Put it down. | Full view, type under the light |
| 1 | Three buzzes | It's only a message. It's only a code. It's only a call. You know how this goes. | Pinned, one line at a time |
| 2 | The light crosses | Let it come to you. | Pinned, camera rises to the computer |
| 3 | Reveal | Orither puts your Android phone on your computer. | The monitor grows into the real window |
| 4 | Codes | The code is one click away. | One giant number |
| 5 | Chats | Texts and WhatsApp, in one window. | Wide window, cropped by the edge |
| 6 | Calls | Answer from the keyboard. | Split, the call at true size |
| 7 | Apps | Any app, in a window of its own. | Overlapping windows |
| 8 | Photos and files | Take the photo there. Use it here. | Edge to edge strip |
| 9 | The turn | Fine. Pick it up. | The phone flips and faces you |
| 10 | Anywhere | Next to you, or not. | A line you drag |
| 11 | Set up | Plug it in once. | Three real steps |
| 12 | Film | One minute of not picking it up. | Grows to the full width, the dot lands in its button |
| 13 | Plain facts, questions | No account. No ads. No tracking. | Type only, then a list |
| 14 | Download | One button for this computer | Centred on the button |
| 15 | Footer | You picked it up N times. | Giant wordmark, the dot goes home |

Other pages: `/features` (everything, its limits, Windows beside Linux), `/brand` (files, colours, type), 404.

### How it is walked through

- **One gesture, one line.** Up to "Let it come to you." a turn of the wheel, a swipe or a key goes exactly one line on or back (`src/motion/steps.ts`), however hard it is pushed. From there on the page scrolls freely, and the scroll itself carries the light to the computer.
- **Whoever stops is shown how to go on:** the dot falls down its line and lands, and a press on it does what a scroll would.
- **The gate** is what lets the page make sound, and it is honest about loading: the ring shows what has arrived. It shows once in a tab, never to somebody who comes by a link to a place in the page, never with reduced motion, and "Play without sound" is beside it.

## Languages

English, Italian, German, French, Spanish for Spain and for Latin America, Portuguese for Brazil and for Portugal, Dutch and Polish. Each is written for its country, not translated word by word: its own word for the phone, its own searches in the title and the description, its own quotation marks. `hreflang` names them to search engines. A visitor whose browser speaks another of them is told so in the gate and never sent there. Orither itself speaks English only, and every language says so.

A line that is too long for its place is set smaller, down to seven tenths, before it may touch the phone.

## Colour

| Role | Value | |
| --- | --- | --- |
| Night | `#0b0b0b` | The desk, before the light is on |
| Ground | `#171717` | The app's own background, from the reveal on |
| Raised | `#1f1f1f` | Panels |
| Line | `#2e2e2e` | |
| Ink | `#ebebeb` | |
| Muted | `#a3a3a3` | AA on Night and Ground |
| Green | `#3ddc84` | Orither only. Never seen before the reveal |

Light under the phone: coral `#ff7350` a message, blue `#5a9bff` a code, amber `#ffb340` a call. They are light, never fills or text. Greys are neutral: no blue in them.

## Type

Funnel Display for headlines, Funnel Sans for everything else, both served from the site. Headlines are tight (-0.045em, leading 0.92), text is 17 to 18 px at 1.5. The wordmark or the mark, never side by side: the mark is the wordmark made small.

## Motion

- One clock: GSAP's ticker drives Lenis, ScrollTrigger and the desk.
- Eases: `land` (fast, then a long settle) for arrivals, `leave` (short, accelerating) for exits. No bounce, except the phone meeting the desk.
- Primary targets answer by landing: the dot arrives and the ring goes out. Colour alone is never the answer.
- At rest the phone buzzes now and then and creeps a little.
- Under the pointer, or with the keyboard on it, the phone rises and its light comes out. The frame of the focus lies as the phone does.
- From one page to another, the next one opens out of the dot in the name. On the features page the dot is the full stop of the title, and goes from there to a vote, a caret, a finger and the sign that a phone is there.
- A window stands in its chapter's light as the phone does: it catches on the edge the light comes from and falls on the surface next to it (`.shot`, `--lit`, `--from`).
- What waits for its entrance is see-through, never hidden: the keyboard and a screen reader find it before it has come in.
- Everything in a picture that looks like a button and can be reached does something: Mum can be answered, and declined. She tries again.
- On a phone, and wherever the page is all words, the dot travels in the margin and never over a line that is being read.
- `prefers-reduced-motion`: no smooth scroll, no pinning, no loader. Each scene is a still with its text, in order.
- No WebGL: the same stills.
- Sound is on for whoever plays the memory, off for everybody else, and one press away. All of it is recordings from sound libraries (`SOUNDS.md`), none of it made for the site. The page is quiet while the film is heard. On a touch phone, "Let it buzz" makes the visitor's own phone buzz.

## Honesty

- Every picture of Orither is the real interface with made-up people and apps. No drawn screenshots.
- No numbers that were not measured, no quotes, no logos of others.
- `/features` keeps the README's known limits, and the home page links to them.
- Say what the relays see: that two devices talk, and from where, never what they say.
- "Fine. Pick it up." shows the second screen as Linux only, as it is.
- The WhatsApp chapter says that Orither's client is not WhatsApp's own and that linking it is at the user's risk.

## Budget

LCP under 2.5 s on a throttled phone, CLS under 0.05, script under 300 KB gzipped, first load under 3 MB. The desk's code loads after the headline. The film loads only when it is played.
