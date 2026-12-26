# Wireless Monitor

A phone or tablet becomes an extra, extended monitor for the computer, over Orither's
link, with touch and pen going back as input. This page holds what the spike of
7 December 2026 proved, with its numbers, what it found that the design did not expect,
and the plan from here. The design it tested is the review's (portal RemoteDesktop with
a VIRTUAL ScreenCast source, GStreamer into a hardware H.264 encoder, libei for input,
MediaCodec on the phone).

## How it was tested

All of it ran in a nested KDE session, never on the owner's desktop:
`tools/testbed/monitor.sh` starts KWin 6.8.3 on a virtual framebuffer with its own
Wayland socket, session bus, PipeWire and WirePlumber (the `policy` profile: no sound
cards, cameras or Bluetooth), portals and permission store, all under `env -i` with
scratch XDG directories ([testing](testing.md#a-wireless-monitor)). The portal's
dialog and the new output appear in that KWin only.

- `crates/orither-monitor` is the code: `portal` (the session), `capture` (GStreamer),
  `input` (libei through the `reis` crate), `record` (the phone's input records) and
  `sps` (see [Decoders that wait](#decoders-that-wait)).
- `examples/spike` drives it and measures; `examples/board.py` is a GTK window on
  one output that keeps moving (scrolling text, sliding blocks) and logs every touch
  and pointer event it gets; `examples/decode_probe` decodes the captured H.264 on an
  Android device with MediaCodec, through `app_process`, so it needs no app installed.
- The phone was a separate Android 16 tablet emulator, since the test phone was busy
  with another session: `avdmanager create avd -n orither-monitor -k
  "system-images;android-36;google_apis_playstore;x86_64" -d pixel_tablet` (2560×1600
  at 320 dpi), booted like `android.sh` boots its own but on port 5582, and reached
  through the same adb server on 5040.

The machine: i7-12700K, RTX 3060 (driver 620.85) and the Intel iGPU, KDE Plasma 6.8.3,
xdg-desktop-portal 1.22.1, PipeWire 1.6.12, GStreamer 1.28.9. The nested KWin
composites on the RTX 3060. A local LLM server kept that GPU 50–80% busy during the
runs, which throttled KWin's compositing in some of them: the frame rates below vary
for that reason, the per-picture latencies do not.

## (a) The monitor and its size: proved on KDE

- With the app pre-authorized, `Start` takes 11–151 ms (typically 20–40) and
  returns one stream: node, `pipewire-serial`, size 1920×1080, `source_type` 4 and
  `mapping_id` `Virtual-virtual-xdp-kde-dev.orither.desktop`. The output appears at
  once, right of the existing one (1920,0).
- **The size follows the caps.** `pipewiresrc … ! video/x-raw,width=1280,height=800`
  turned it into 1280×800; a new pipeline on the same node with 2560×1600 resized it
  to 2560×1600. `Close` removed it and KWin moved the board's window back.
- **Scale and position are remembered.** `kscreen-doctor output.<uuid>.scale.1.5
  output.<uuid>.position.0,1200` gave 1280×720 logical pixels at 0,1200, and the next
  session's output came back there, at 1.5, with the same UUID. `kscreen-doctor` cannot
  address it by name: it splits arguments on dots, and the name has `dev.orither.desktop`
  in it.
- The output's name is the stream's `mapping_id`, GTK's connector name and the libei
  region's `mapping_id`, all the same string.

What the portal needs that the design did not say:

- **Register needs a desktop file named after the app id**, `dev.orither.desktop.desktop`,
  and GLib drops a desktop file whose `Exec` is not on PATH. Without it `Register` fails
  ("App info not found") and the portal names the app after the caller's systemd scope:
  the first-time dialog said "Allow Claude to gain remote control privileges?", because
  the spike ran inside Claude's scope. Orither's AppImage writes `orither.desktop`, so as
  shipped the app id is `orither` (from the scope Plasma launches it in) and Register
  with `dev.orither.desktop` would fail. Either register `orither`, or install the desktop
  file under the app id: a decision below.
- The dialog lists "See what's on the screen" and "Move the pointer and type keystrokes",
  with "Allow the application to do this without asking next time" ticked. It does not
  mention a new monitor.
- KDE's pre-authorization works: `kde-authorized` / `remote-desktop` / `<app id>` =
  `yes` in the permission store skips the dialog and shows only a notification. It is
  meant for headless machines; Orither should not set it for people.
- xdg-desktop-portal-kde crashed (SIGABRT) once when D-Bus started it before KWin was
  ready; D-Bus started it again on the next call. A real session never meets this.

## (b) Encoding: proved, with one GStreamer bug worked around

`pipewiresrc` (BGRA in system memory) into each encoder as the design gives them, then
`h264parse config-interval=-1`, an appsink, 10 s each with the board animating, after a
1 s warm-up. *Encode* is a picture's time inside the encoder element; *to H.264* is from
`pipewiresrc` handing it on to the appsink having the access unit, which adds the colour
conversion where there is one. CPU is a share of one core.

At 1920×1200:

| Encoder | fps | Encode median / p95 | To H.264 | Encoding process | KWin | GPU |
|---|---|---|---|---|---|---|
| none (KWin's readback alone) | 60.0 | – | – | 0.4% | 19% | – |
| `nvh264enc` | 59.5 | 4.1 / 5.1 ms | 4.1 ms | 17% | 28% | NVENC 7% |
| `vah264lpenc` (Intel) | 44.5 | 3.7 / 5.2 ms | 5.8 ms | 12% | 18% | video 11%, VE 5% |
| `vah264enc` (Intel) | 55.3 | 4.2 / 6.1 ms | 5.9 ms | 14% | 24% | render 13%, video 9%, VE 6% |
| `x264enc` | 59.4 | 2.2 / 2.9 ms | 6.0 ms | 123% | 21% | – |
| `openh264enc` | 28.6 | 12.3 / 43 ms | 17.2 ms | 62% | 13% | – |

At 2560×1600 (the board itself reached 58 fps here):

| Encoder | fps | Encode median / p95 | To H.264 | Encoding process | KWin | GPU |
|---|---|---|---|---|---|---|
| none | 58.3 | – | – | 0.5% | 26% | – |
| `nvh264enc` | 40.7 | 6.5 / 9.5 ms | 6.5 ms | 15% | 23% | NVENC 9% |
| `vah264lpenc` | 53.5 | 6.5 / 10.1 ms | 8.7 ms | 14% | 30% | video 26%, VE 9% |
| `vah264enc` | 46.0 | 6.9 / 9.2 ms | 9.8 ms | 17% | 28% | render 17%, video 13%, VE 9% |
| `x264enc` | 44.6 | 4.5 / 6.4 ms | 11.5 ms | 167% | 29% | – |
| `openh264enc` | 22.1 | 20.8 / 69 ms | 27.7 ms | 99% | 15% | – |

NVENC's 1920×1200 row is from the first run, which had less GPU contention; the
second run measured 3.6 / 6.4 ms at 39 fps. A shorter run of the VA encoders reached
60 fps, at 3.6 / 4.0 ms (VA-LP) and 4.0 / 4.3 ms (VA). Intel GPU time comes from the encoding
process's DRM fdinfo; NVIDIA's from `nvidia-smi`'s encoder utilization.

- **NVENC, VA-LP and VA are all usable**, at 4–7 ms a picture; VA's low-power encoder
  is the Intel choice. x264 works but costs 1.2–1.7 cores. OpenH264 cannot keep up and
  undershoots its bit rate; drop it.
- **A key frame on request** (the pacer's hook) came on the next picture, 16–18 ms
  at 60 fps, with every encoder at 1920×1200 and VA-LP and x264 at 2560×1600; NVENC
  took 34 ms and VA 75 ms there, one request each.
- **The bit rate changes while playing** with every encoder (halved mid-run: NVENC
  7.8 → 6.5 Mbit/s, VA-LP 15.9 → 6.7, x264 13.5 → 7.6). CBR undershoots on simple
  content, so the bit rate is a ceiling, not a constant.
- **A still desktop costs almost nothing**: KWin renders only on damage. With
  `keepalive-time=100`, the last picture goes again ten times a second: NVENC 8 kbit/s
  and 1.5% CPU, x264 40 kbit/s and 11%, KWin 0%.

Found along the way:

- **`pipewiresrc` says it is not live until its stream streams** (PipeWire 1.6.12:
  `is_live` is read from `stream.is-live` only once started, and is false before), but
  encoders ask while negotiating caps. GStreamer's VA encoders then keep up to four
  pictures back (`preferred_output_delay`): 34 ms at 1920×1200 and 65 ms at 2560×1600
  before the fix. `capture` answers the latency query as live with a pad probe; an
  upstream bug to report.
- **x264 came out High 4:4:4 Predictive**: from BGRA, `videoconvert` offers Y444 first.
  Phone decoders refuse that profile. `capture` asks for I420.
- NVENC writes Baseline with three reference frames and no bitstream restriction;
  `capture` asks for High (CABAC), and `sps` fixes the restriction.
- GstVideoEncoder shifts timestamps by 1000 hours, so pictures are paired by order to
  time them, not by PTS.

## (c) Input over libei: proved on KDE

`ConnectToEIS` after `Start`, `reis` as a sender. KWin offers one absolute device with
a region for every output, each with the output's name as `mapping_id`:
`Virtual-0 at 0,0 1920x1200` and `Virtual-virtual-xdp-kde-dev.orither.desktop at
1920,0 1920x1080`. The device was ready as soon as the socket was read.

- **Touch lands exactly**: a touch at (0.25, 0.25) reached the board on the monitor
  at (479.8, 269.8) of 1920×1080, which is 0.25 × 1919 and 0.25 × 1079; moves in
  steps of 0.01 arrived as 19.2-pixel steps; two fingers at once arrived as two
  sequences; the absolute pointer and a click landed at the centre (959.5, 539.5).
- **Nothing reached the other output**: a second board there logged no event.
- **It follows a resize**: once a pipeline negotiated 1280×800, KWin replaced the
  device; the new region was `1920,0 1280x800`, and (0.25, 0.25) landed at
  (319.8, 199.8).
- `ConnectToEIS` works once per session ("Session is already connected"), so one
  connection serves the whole session, and a seat must be bound with exactly the
  capability bits it advertised ("Invalid capabilities" otherwise).

## (d) Decoding on Android: proved on the emulator, not yet on a phone

The captures above, fed to every AVC decoder at 60 fps onto an `ImageReader` surface,
with `KEY_LOW_LATENCY` off and on. *Latency* is from `queueInputBuffer` to the decoded
picture.

| Decoder | Stream | Low latency | Median / p95 | Held before the first picture |
|---|---|---|---|---|
| `c2.goldfish.h264.decoder` (host GPU) | NVENC 1920×1200 | off / on | 4.0 / 8.2 ms, 4.0 / 7.7 ms | 4 / 2 |
| same | VA-LP 1920×1200 | on | 6.9 / 18 ms | 3 |
| same | x264 1920×1200 | on | 2.9 / 3.9 ms | 1 |
| same | NVENC 2560×1600 | on | 6.9 / 11 ms | 2 |
| `c2.android.avc.decoder` (software) | NVENC, as NVENC wrote it | either | 220 ms | 14 |
| same, and `OMX.google.h264.decoder` | NVENC, VA-LP, x264 with `sps` | either | 36–37 ms | 3 |

- No decoder on the emulator advertises `FEATURE_LowLatency`; the goldfish decoder
  still takes `KEY_LOW_LATENCY` and holds fewer pictures with it.
- The software decoders give a picture back only once more input arrives, which is
  what the 100 ms keepalive is for.
- The goldfish decoder decodes on the host's GPU, so these numbers say the streams
  decode and how decoders behave, not how fast a phone is. Phones' hardware decoders
  (Qualcomm, MediaTek, Exynos, Tensor) need measuring on real devices.

### Decoders that wait

A decoder that is not told how many pictures may wait before one is shown holds as
many as the level allows. NVENC's SPS says nothing, so Android's software decoder held
14 pictures: 220 ms. `sps::low_latency` rewrites the SPS in every config packet with a
VUI bitstream restriction of no reordering and a buffer of exactly the reference
frames (Moonlight does the same on the phone); the same decoder then held what its own
pipeline needs, 36 ms. Checked with an independent parser and by decoding.

## KDE and GNOME

KDE: everything above. **GNOME was not tried**: GNOME Shell, Mutter and
xdg-desktop-portal-gnome are not installed here, and installing them needs root.
A container (Docker is available) with a headless `gnome-shell` and its portal would
do it without touching the system, at the cost of downloading an image and packages,
about 1–2 GB: a decision below. From the sources, GNOME should need no change in
`orither-monitor`: the same calls, the dialog has a "Virtual Monitor" tile, Mutter
resizes on renegotiation (42+), `NotifyTouch*` honour the stream, and libei regions
carry `mapping_id`.

## Not measured yet

- Glass to glass and touch to photon, on a real tablet over 5 GHz Wi-Fi (the home
  router isolates Wi-Fi clients: use a hotspot).
- Phone hardware decoders, with and without `KEY_LOW_LATENCY` and Moonlight's vendor
  keys.
- dmabuf zero-copy; which GPU a real session composites on when the encoder is the
  other one.
- Plasma before 6.8 (no negotiated size).

## Phase 1

What exists now, in this branch:

- **The link** (`orither-link`): `rate` (`BitRate`, `Lateness`, and `monitor_top`: 20 Mbit/s
  locally, 8 over the internet, 4 through a relay, none over Bluetooth), moved from the
  viewer, which now uses it from there. `video::pace_over` and the `Sending` trait:
  the pacer tells the sender's encoder to make a key frame the moment it skips (no round
  trip), when it dropped pictures and how late confirmations come; `packet` and `session`
  frame encoder output as scrcpy does; `pace_over` paces over any pair of streams.
- **The computer** (`orither-monitor`): the portal session, the capture with encoder
  probing (NVENC, VA-LP, VA, x264), live bit rate, key frames on demand and the SPS fix,
  libei input, the input records and their translation (fingers as touch, pen and mouse as
  the absolute pointer, a pen's contact as the left button), and `session`, which ties them
  to the link. `desktop/src-tauri/src/features/monitor.rs` answers `monitor.start`, takes
  `monitor.video` and `monitor.input`, fits the size to the route and keeps a monitor 30 s
  after its link drops; behind the `monitor` cargo feature, off by default.
- **The phone**: `MonitorActivity` (full screen, immersive, kept on, cutout used, 60 Hz,
  low-latency Wi-Fi lock), `MonitorDecoder` (MediaCodec asynchronous, each picture shown
  when ready, `KEY_LOW_LATENCY` where offered, vendor keys otherwise), `MonitorInput`
  (touch, pen with batched samples, pressure and tilt, mouse, hover, wheel), and
  `LinkStream.receiveVideo()` with `receiveVideo` in `orither-ffi`.

Tried end to end, without a real phone:

- `examples/loopback` runs the computer's side with a stand-in for the phone that
  receives and confirms as the phone's link does. On a fast pipe: 47 fps, nothing behind.
  Limited to 3 Mbit/s (`ORITHER_TEST_VIDEO_KBPS`): the bit rate came down from 20 to 12,
  7.2, 4.3 and 2.6 Mbit/s within seconds and settled around 2–3; the pacer skipped 8
  times and each time the encoder made a key frame at once without being asked; 51 fps
  went on arriving, 75 ms behind on average; all 1277 pictures received decoded on Android.
- With `--serve`, the same stream went through `adb reverse` to the app's own
  `MonitorDecoder` on the tablet emulator (`decode_probe/MonitorProbe.java`, run with
  `app_process` on the installed debug app): 981 pictures shown in 20 s, never more than
  60 ms apart, the bit rate following what the tunnel carried (4.3 up to 7.5 Mbit/s).

Tried end to end on 11 December 2026, with the emulator linked to a test copy of Orither
running inside the nested KDE session ([testing](testing.md#a-wireless-monitor)): the
phone's Home offers **Use as a second screen** once the computer's `monitor.offer` says
it can; KDE made a 1080×2400 output for the phone at scale 1.5 and NVENC encoded it; a
window moved onto it showed on the phone. Over the USB cable route, and the monitor
survived the cable being pulled and plugged back: the phone opened it again by itself and
got the same output, its windows where they were, about 0.6 s later.

Since then:

- **The monitor is on by default** (the `monitor` cargo feature), and `monitor.offer`
  says whether this desktop can make one, so other systems and desktops offer nothing.
- **A USB route** ([architecture](architecture.md#usb-cable)): adb's forwarding as a
  transport of its own, preferred over every other, which carries the monitor at up
  to 40 Mbit/s.
- **The computer's screens** (`screens`): the same capture and pacing, but of the
  monitors that are plugged in, at their own size, through a remote desktop session of
  `MONITOR` sources, and the pointer put on the screen the phone shows. Proved in the
  nested session with two outputs: both listed left to right, the pointer landed at
  the middle of each, each streamed at 1920×1080.
- **The computer's screens on Windows** (`crates/orither-monitor/src/windows`): Windows
  Graphics Capture takes the monitor's pictures, which copes with laptops that have two
  graphics cards, and Media Foundation encodes them, with the graphics card's H.264 encoder
  where one works and Windows' own on the processor otherwise. An encoder counts as working
  once its first picture came out. The stream is the same as from Linux: no B-frames, key
  frames only when asked for, a bit rate that changes as it runs. Where the encoder does not
  take the monitor's size, the picture goes out at half of it.

  A bit rate alone does not keep the picture moving over a narrow link: Windows' own encoder
  overshoots it by far when a page scrolls. So each picture gets its own quantizer
  (`budget.rs`), from what changed, what the pictures before took and how late the link
  delivers: coarse while things move, and sharper step by step once they stand still. Windows'
  own encoder keeps to it. Whether those of graphics cards do was not tried, as the test
  machine has none. In that machine, over a link of 2 Mbit/s, a page that scrolls came at 26
  to 29 pictures a second and never fewer than 18, where the encoder's own control gave 12 to
  18 with whole seconds of none. At 1 Mbit/s it is 12 to 13. A window that opens shows with
  pauses of at most 0.15 s; the longest, up to 0.6 s, is right at the start, while a still
  photo behind the windows gets sharp. After one start of
  Windows, while OneDrive's setup kept the processor busy, single seconds fell to 4.

  Windows lets any program capture the screens and asks nobody, so Orither asks, in its own
  window (`features/screens/windows.rs`): once, always or no, for each phone, and the
  question goes after two minutes. Always is kept with the time the phone was linked, so a
  phone linked anew is asked about anew. The phone itself cannot answer
  ([architecture](architecture.md#trackpad-and-keyboard)). While a phone sees the screens, Windows draws its
  yellow border round the screen, and the icon beside the clock, which Windows 11 hides until
  the person moves it out, and the window's button in the taskbar have a red dot. The icon's
  menu offers to stop it, which also takes Always back.

Still not tried: the input stream from the phone to libei on the monitor in one piece
(each part is tested), and anything on a real device.

### Resolutions and turning

KWin makes a virtual output with one mode, the size its consumer negotiates, and follows
only that: the person's changes in the display settings never reach the stream. KWin keeps
the stream at the size negotiated (`followsStreamSize`) and draws the output into it, so a
monitor turned upright, its mode now 1080×2400 against a 2400×1080 stream, filled part of
the picture on the phone. Its virtual outputs take custom modes, though, and resize to
whatever size the consumer asks for, taking the size they already have as no change.

So (`kscreen.rs`, `session.rs`):

- Once the pictures start, the output gets three custom modes of the phone's shape, 0.8,
  ⅔ and ½ of its size, both sides multiples of 8, through `kscreen-doctor`
  (`output.<id>.addCustomMode.<w>.<h>.60000.full`, by id: the output's name has dots in
  it). The person's own custom modes stay. Only missing ones are added: removing a custom
  mode in use makes KWin list it twice. KWin drops custom modes from the list when its
  consumer resizes the output and a list set again unchanged would not bring them back, so
  when custom modes are there but not listed, all are removed in one run and added in the next.
- KWin remembers the output (`kwinoutputconfig.json`): mode, custom modes, turn, scale. The
  next monitor comes back at the person's last resolution, and when the pictures start at
  the phone's size and KWin resizes the output, it puts that resolution back by itself. So
  the monitor waits until KWin resized it (its preferred mode is the phone's size), adds the
  missing modes, and only then follows changes; `kscreen-doctor` asked sooner tells of the
  size before. The modes KWin works out (CVT) run just under 60 Hz (59.94, 59.953), and its
  stream offers at most the refresh rate of the mode the output had when it was made, so
  the capture asks for 60 fps, then each hundredth of a hertz down to 59, then 50, 48, 30, 25
  and 24, of which PipeWire takes the first within the offer. Asking for exactly 60, 0.6.3's
  monitor never started after the person had picked another resolution.
- KWin replaces the libei device whenever outputs change. On a new region the monitor
  asks `kscreen-doctor -j` for the output's current mode and rotation (left and right
  turn it upright) and, if the pictures are another size, starts the pipeline again at
  that size: KWin finds it the size it has and keeps its mode. A session packet goes
  before the new SPS, and the phone starts its decoder again. Without KDE, a region
  turned the other way than the pictures turns them.
- The phone shows a picture of another shape whole, centred on black, and turns its
  screen when the picture's shape turns (`MonitorActivity.fit`).
- Pictures started again (the phone back after a drop) keep the size the person chose.
- The nested session's KWin (virtual backend) streams a new mode at the refresh rate the
  output started with, so a resolution changed while the monitor runs does not show the
  frame-rate problem there: close the monitor and open it again to see it.

### In the AppImage

0.6.0's AppImage captured nothing on the owner's KDE Plasma: the AppImage carries Ubuntu
22.04's GStreamer 1.20 (WebKit needs the one it was built with), and with it:

- `pipewiresrc` from PipeWire 0.3.48 has no `target-object`, and named by node id it still
  cannot take KWin 6.8's buffers ("error alloc buffers: Invalid argument", then
  not-negotiated);
- its `nvh264enc` knows only NVENC's old presets, which driver 620 refuses ("Selected preset
  not supported", rate control `cbr-ld-hq` unsupported);
- it has no `vah264enc`, only gstreamer-vaapi.

One process cannot hold two GStreamers, so in the AppImage (`APPDIR` set) the capture runs in
`orither-capture` (`sidecar.rs`, bundled as a Tauri sidecar beside `orither`), started with an
empty environment but for who and where it runs, and `LD_LIBRARY_PATH` set to the system's
library folder, ahead of the RUNPATH (`$ORIGIN/../lib`) the bundler gives every sidecar. It
captures with the system's GStreamer, as Orither from a package does, and sends the encoded
pictures back on its standard output; key frames and bit rates go to its standard input. The
portal's PipeWire descriptor is inherited. A system without GStreamer of its own gets the
capture in-process, which fails as before, and the phone now hears why (`monitor.failed`)
instead of trying five times and saying the computer could not be reached.

The capture also sets only the encoder options the element in use has (`settable`), and names
the stream by node id where `pipewiresrc` knows no serials, which helps the packages on older
systems.

## Plan

Estimates for one developer who knows the codebase, as in the design.

| Piece | Design's estimate | State | Left |
|---|---|---|---|
| Spike | 3–4 days | done on KDE; GNOME needs the container | 1 day for GNOME |
| Portal session, lifetime, restore tokens | 3–4 days | session, token, 30 s grace done | 2 days: notice `monitor.ended` when the desktop closes it, set the scale once from the phone's density (by UUID), remember per phone |
| GStreamer pipeline, encoder probing | 4–6 days | probing by trying, live fixes, resolutions and turning done | 2 days: which render node VA uses on multi-GPU machines, dmabuf later |
| Link plumbing, pacer hooks, BitRate move | 2–3 days | done | – |
| libei input | 3–5 days | done in pieces | 1 day: one live run from the phone's records |
| Desktop feature | (in the above) | done behind the flag | – |
| Android activity, decoder, input, sizing | 6–8 days | activity, decoder and input written; decoder proved on a live stream; turns with the monitor | 3–4 days: pen on a real tablet, the decoder restarting with a key frame after an error |
| UI (tray and main window "Extend to …", phone card, Quick Settings tile) and docs | 3–4 days | not started | 3–4 days |
| Device and network testing | 4–5 days | not started | 4–5 days (hotspot, not the home Wi-Fi) |

About 17–21 working days of phase 1 are left, 3½ to 4 weeks, against the design's 5–7
weeks for all of it. Phase 2 and 3 are as the design gives them: pen pressure through
uinput 1–2 weeks; dmabuf, cursor metadata, HEVC, 90/120 Hz, the scale tag 2–3 weeks; a
USB route 1–2 weeks; Windows 4–6 weeks once a driver can be signed; wlroots 1–2 weeks.

## For the owner to decide

- **The app id.** Register `orither` (what the AppImage's desktop file and Plasma's
  scope give today), or ship a desktop file named `dev.orither.desktop.desktop` so the
  id matches the Tauri identifier. The restore token, KDE's remembered layout and the
  dialog's wording all follow it, and changing it later loses them.
- **GNOME testing**: a container with a headless GNOME Shell, about 1–2 GB of
  downloads, or a GNOME machine or VM.
- **Real devices**: which phone and tablet to measure decoding and latency on (the
  phone rules apply: masked screenshots, no real messages).
- **Windows driver signing**: SudoVDA has the best API but is unsigned; VirtualDrivers'
  VDD is signed through SignPath. Shipping an unsigned driver means test-signing mode,
  which people should not have to turn on.
- **Pen pressure on Linux**: a uinput tablet needs a udev rule giving the user
  `/dev/uinput` (as Weylus does), which the AppImage cannot install by itself; deb/rpm
  could. Without it, the pen is a pointer.
- **OpenH264**: drop it as a monitor encoder (it cannot keep up); x264 stays as the
  software fallback, at 1.2–1.7 cores.
- **The upstream bugs**: report `pipewiresrc`'s latency answer (PipeWire) and KDE's
  `NotifyTouch*` ignoring its stream (from the review).
