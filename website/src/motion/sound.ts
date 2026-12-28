// The page's sounds. All are recordings that others gave to everybody: SOUNDS.md says whose.

import musicFile from "../assets/sounds/music.mp3?url";
import { gsap } from "./clock";

const files = import.meta.glob<string>(["../assets/sounds/*.mp3", "!../assets/sounds/music.mp3"], { eager: true, query: "?url", import: "default" });
type Name = "buzz-1" | "buzz-2" | "buzz-3" | "buzz-4" | "down" | "up" | "play" | "lamp" | "light" | "room" | "land" | "copy";

/** How loud each one is beside the others. */
const LOUD: Record<Name, number> = { "buzz-1": 0.8, "buzz-2": 0.8, "buzz-3": 0.8, "buzz-4": 0.8, down: 0.75, up: 0.35, play: 0.6, lamp: 0.45, light: 0.3, room: 0.22, land: 0.1, copy: 0.22 };
/** How long the phone buzzes in each recording. */
const BUZZ = [["buzz-1", 0.24], ["buzz-2", 0.34], ["buzz-3", 0.54], ["buzz-4", 1.14]] as const;

const buffers = new Map<Name, AudioBuffer>();
let loading: Promise<void> | undefined;
let audio: AudioContext | undefined;
let out: GainNode | undefined;
let room: GainNode | undefined;
let music: { gain: GainNode; tape: HTMLAudioElement } | undefined;
let on = false;
let lit = false;
let quiet = false;
const tellers = new Set<(on: boolean) => void>();

/** Fetches the sounds and reads them, which needs no leave from anybody. */
export const load = () => (loading ??= Promise.all(Object.entries(files).map(async ([file, url]) => {
  const bytes = await (await fetch(url)).arrayBuffer();
  buffers.set(file.slice(file.lastIndexOf("/") + 1, -4) as Name, await new OfflineAudioContext(1, 1, 44100).decodeAudioData(bytes));
})).then(() => undefined));

export const soundOn = () => on;
export const onSound = (tell: (on: boolean) => void) => { tellers.add(tell); };

function start(name: Name, to: AudioNode, loop = false) {
  const source = new AudioBufferSourceNode(audio!, { buffer: buffers.get(name)!, loop });
  source.connect(to);
  source.start();
  return source;
}

/** Turns the sound on or off. It can only come on from a click. */
export async function setSound(want: boolean) {
  if (want && !audio) {
    audio = new AudioContext();
    out = new GainNode(audio, { gain: 0 });
    out.connect(audio.destination);
  }
  if (!audio || !out) return;
  if (want) await Promise.all([audio.resume(), load()]);
  on = want;
  if (on && !room) {
    room = new GainNode(audio, { gain: 0 });
    room.connect(out);
    start("room", room, true);
  }
  out.gain.setTargetAtTime(on && !quiet ? 1 : 0, audio.currentTime, 0.06);
  setRoom();
  for (const tell of tellers) tell(on);
}

/** At night there is the room and its clock. In the light there is music, quietly. */
function setRoom() {
  if (!audio || !out) return;
  room?.gain.setTargetAtTime(lit ? 0 : LOUD.room, audio.currentTime, lit ? 0.5 : 1.2);
  if (on && lit && !music) {
    const tape = new Audio(musicFile);
    tape.loop = true;
    music = { tape, gain: new GainNode(audio, { gain: 0 }) };
    new MediaElementAudioSourceNode(audio, { mediaElement: tape }).connect(music.gain).connect(out);
  }
  if (!music) return;
  const { tape, gain } = music;
  gain.gain.setTargetAtTime(on && lit ? 0.3 : 0, audio.currentTime, lit ? 2.2 : 0.6);
  if (on && lit) void tape.play().catch(() => undefined);
  else gsap.delayedCall(3, () => { if (!on || !lit) tape.pause(); });
}

export function setLight(is: boolean) {
  if (is === lit) return;
  lit = is;
  setRoom();
}

/** Silence while something else is heard. */
export function hush(is: boolean) {
  quiet = is;
  if (audio && out) out.gain.setTargetAtTime(on && !quiet ? 1 : 0, audio.currentTime, 0.25);
}

export function play(name: Name, strength = 1, rate = 1) {
  if (!on || !audio || !out || !buffers.has(name)) return;
  const gain = new GainNode(audio, { gain: LOUD[name] * strength });
  gain.connect(out);
  start(name, gain).playbackRate.value = rate;
}

/** The recording whose buzz is nearest to this long. */
export const buzzSound = (long: number) => play(BUZZ.reduce((best, one) => (Math.abs(one[1] - long) < Math.abs(best[1] - long) ? one : best))[0]);

document.addEventListener("visibilitychange", () => {
  if (!audio || !on) return;
  if (document.hidden) { void audio.suspend(); music?.tape.pause(); }
  else void audio.resume().then(setRoom);
});
