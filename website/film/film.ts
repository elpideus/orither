// The film as a function of its time in seconds: `film.draw(12.5)` is the frame at 12.5 s, whichever came before it.
// What is heard is written down beside what is seen, in `film.sounds`, and tools/film.mjs mixes it.

import { gsap } from "gsap";
import { CustomEase } from "gsap/CustomEase";
import { TextureLoader } from "three";
import { BUZZES, type Kind } from "../src/scene/buzz";
import { Desk, PHONE, SCREEN } from "../src/scene/desk";

gsap.registerPlugin(CustomEase);
CustomEase.create("land", "0.16,1,0.3,1");
CustomEase.create("leave", "0.6,0,0.9,0.3");

/** The music: 79 beats a minute, four to a bar. It starts as the computer comes on. */
const BEAT = 60 / 79;
const BAR = 4 * BEAT;
const MUSIC = 21.6;
const bar = (n: number, beat = 0) => MUSIC + n * BAR + beat * BEAT;
const LENGTH = bar(11) + 5.2;

const film = document.querySelector<HTMLElement>("[data-film]")!;
const one = <E extends Element = HTMLElement>(name: string) => film.querySelector<E>(`[data-${name}]`)!;
const all = (name: string) => [...film.querySelectorAll<HTMLElement>(`[data-${name}]`)];
const sounds: { name: string; at: number; gain: number }[] = [];
const hear = (name: string, at: number, gain = 1) => void sounds.push({ name, at, gain });

// ---- What the desk shows -------------------------------------------------------------------------------------

const desk = new Desk(one<HTMLCanvasElement>("canvas"), { ratio: 1 });
desk.resize(1920, 1080);
const REST = { x: 0.7, z: 0.14, turn: 0.42 };
const seen = { key: 0, light: 1, green: 0, cross: 0, orb: 0, lit: 0, picture: 0, lift: 0, roll: 0, pitch: 0 };
const eye = { x: 0, y: 0, z: 0, atX: 0, atY: 0, atZ: 0, fov: 30, shiftX: 0, shiftY: 0 };

interface Buzz { at: number; long: number; kind: Kind }
const buzzes: Buzz[] = [];
const names = { 0.24: "buzz-1", 0.34: "buzz-2", 0.54: "buzz-3", 1.14: "buzz-4" } as Record<number, string>;
function buzz(kind: Kind, at: number, rounds = 1) {
  for (const [start, long] of BUZZES[kind].beats.slice(0, rounds === 1 ? undefined : rounds)) {
    buzzes.push({ at: at + start, long, kind });
    hear(names[long], at + start);
  }
}
const smooth = (from: number, to: number, x: number) => { const t = Math.min(1, Math.max(0, (x - from) / (to - from))); return t * t * (3 - 2 * t); };
/** The light comes on with a buzz and stays for a while after the last one. */
const LIT = [{ kind: "message", from: 4, to: 7 }, { kind: "code", from: 7.5, to: 10.2 }, { kind: "call", from: 10.7, to: 16.3 }, { kind: "message", from: LENGTH - 4.4, to: LENGTH - 0.75 }] as const;

function drawDesk(time: number) {
  const { state } = desk;
  let shake = 0;
  for (const { at, long } of buzzes) shake = Math.max(shake, smooth(at, at + 0.03, time) * (1 - smooth(at + long - 0.05, at + long + 0.04, time)));
  const lit = LIT.find(({ from, to }) => time >= from && time < to);
  const light = lit ? smooth(lit.from, lit.from + 0.12, time) * (1 - smooth(lit.to - 0.5, lit.to, time)) * seen.light : 0;
  film.style.setProperty("--light", String(light));
  Object.assign(state.phone, { ...REST, lift: seen.lift, roll: seen.roll, pitch: seen.pitch });
  state.buzz = seen.lift > 0.02 ? 0 : shake;
  const { r, g, b } = BUZZES[lit?.kind ?? "message"].light;
  Object.assign(state.light, seen.green ? { r: 0.12, g: 1, b: 0.42, power: seen.green } : { r, g, b, power: light * 1.35 });
  const edge = PHONE.long / 2;
  const start = { x: REST.x - Math.sin(REST.turn) * edge, z: REST.z - Math.cos(REST.turn) * edge };
  const c = seen.cross;
  const rise = Math.max(0, (c - 0.72) / 0.28);
  Object.assign(state.orb, { x: start.x * (1 - c) + Math.sin(c * Math.PI) * -0.5, y: 0.045 + rise * rise * (SCREEN.y - 0.05), z: start.z + (SCREEN.z + 0.05 - start.z) * (1 - (1 - c) ** 1.4), power: seen.orb, size: 1 });
  Object.assign(state.screen, { power: seen.lit, picture: seen.picture });
  state.key = seen.key;
  Object.assign(state.camera, eye);
  desk.computer.visible = c > 0.002 || seen.lit > 0;
  for (let i = 0; i < 4; i++) desk.ripple(-99, 0);
  for (const wave of [...buzzes.map(({ at, kind }) => ({ at, power: kind === "call" ? 1.1 : 0.85 })), { at: DROP, power: 1.6 }].filter(({ at }) => at <= time && at > time - 5).sort((a, b) => a.at - b.at).slice(-4)) desk.ripple(wave.at, wave.power);
  desk.render(time);
}

// ---- What happens when ---------------------------------------------------------------------------------------

const line = gsap.timeline({ paused: true, defaults: { ease: "land", duration: 0.9 } });
/** Words come up from under their line, and go up over it. */
function says(what: Element | string, from: number, to?: number) {
  const words = typeof what === "string" ? film.querySelector(what)! : what;
  const span = words.querySelector("span")!;
  line.set(words, { autoAlpha: 1 }, from).fromTo(span, { yPercent: 112 }, { yPercent: 0, duration: 0.95, immediateRender: false }, from);
  if (to) line.to(span, { yPercent: -112, duration: 0.42, ease: "leave" }, to - 0.42).set(words, { autoAlpha: 0 }, to);
}
/** A shot: the camera stands at one place and drifts to another till the next. */
const shot = (from: number, to: number, a: Partial<typeof eye>, b: Partial<typeof eye>, ease = "none") => line.fromTo(eye, { ...a }, { ...b, duration: to - from, ease, immediateRender: false }, from);

gsap.set([...all("line"), one("reveal"), one("last"), one("home-window"), one("lit-part"), one("night")], { autoAlpha: 0 });

// Night. Nothing yet but a clock.
hear("room", 0);
line.fromTo(one("night"), { autoAlpha: 0 }, { autoAlpha: 1, duration: 0.9, ease: "none" }, 0.7).to(one("night"), { autoAlpha: 0, duration: 0.5, ease: "none" }, 2.6);
line.fromTo(one("black"), { opacity: 1 }, { opacity: 1, duration: 0.01 }, 0).to(one("black"), { opacity: 0, duration: 1.2, ease: "none" }, 2.9);
gsap.set(one("night"), { zIndex: 5 });
line.fromTo(seen, { key: 0 }, { key: 1, duration: 1.4, ease: "none" }, 2.8);

buzz("message", 4);
says(".line.message", 4.55, 7);
buzz("code", 7.5);
says(".line.code", 7.95, 10.2);
buzz("call", 10.7);
says(".line.call", 11.2, 13.7);
shot(0, 7.1, { x: 0.05, y: 3.95, z: 3.05, atX: 0.05, atY: 0, atZ: 0.12, fov: 30 }, { x: 0.05, y: 3.35, z: 2.55, atX: 0.12, atY: 0, atZ: 0.12, fov: 30 });
shot(7.1, 10.3, { x: -1.55, y: 0.55, z: 1.95, atX: 0.42, atY: -0.13, atZ: 0, fov: 30 }, { x: -1.2, y: 0.47, z: 2.02, atX: 0.5, atY: -0.13, atZ: 0, fov: 30 });
shot(10.3, 13.75, { x: 1.7, y: 2.5, z: 1.6, atX: 0.16, atY: 0, atZ: 0.02, fov: 30 }, { x: 1.35, y: 2.15, z: 1.45, atX: 0.2, atY: 0, atZ: 0.02, fov: 30 });

// A hand takes it up, and thinks better of it.
const DROP = 16.05;
says(".line.know", 14.35, 16.7);
hear("up", 13.85);
line.to(seen, { lift: 0.5, roll: 0.24, pitch: -0.1, duration: 0.85, ease: "power2.out" }, 13.85).to(seen, { lift: 0.46, roll: 0.2, duration: 0.95, ease: "sine.inOut" }, 14.7)
  .to(seen, { lift: 0, roll: 0, pitch: 0, duration: 0.4, ease: "power2.in" }, DROP - 0.4).to(seen, { lift: 0.012, duration: 0.06, ease: "power1.out" }, DROP).to(seen, { lift: 0, duration: 0.07, ease: "power1.in" }, DROP + 0.06);
hear("down", DROP);
shot(13.75, 17, { x: -0.5, y: 2.5, z: 2.9, atX: 0.25, atY: 0.1, atZ: 0.05, fov: 32 }, { x: -0.3, y: 2.9, z: 2.8, atX: 0.2, atY: 0, atZ: 0.08, fov: 32 }, "power1.inOut");

// Green, and gone: over the desk and into the computer.
const above = { x: -0.3, y: 2.9, z: 2.8, atX: 0.2, atY: 0, atZ: 0.08, fov: 32 };
const along = { x: -0.55, y: 2, z: 5, atX: 0.1, atY: 1.02, atZ: -1.7, fov: 30 };
const box = { width: 1130, height: 706.25, left: 395, top: 330 };
const square = { x: 0, y: SCREEN.y, z: SCREEN.z + desk.distanceFor(box.height / 1080, 30), atX: 0, atY: SCREEN.y, atZ: SCREEN.z, fov: 30, shiftX: (box.left + box.width / 2) / 1920 - 0.5, shiftY: (box.top + box.height / 2) / 1080 - 0.5 };
says(".line.let", 17.35, 19.7);
line.fromTo(seen, { green: 0 }, { green: 1, duration: 0.7, ease: "power1.inOut", immediateRender: false }, 17.1).to(seen, { green: 0, duration: 0.6, ease: "power1.in" }, 18.9);
shot(17, MUSIC, above, along, "power2.inOut");
line.fromTo(seen, { orb: 0 }, { orb: 1, duration: 0.35, ease: "none", immediateRender: false }, 18.85).fromTo(seen, { cross: 0 }, { cross: 1, duration: MUSIC - 18.95, ease: "power2.inOut", immediateRender: false }, 18.95).to(seen, { orb: 0, duration: 0.25, ease: "none" }, MUSIC);
hear("light", 18.8);
line.to(seen, { lit: 1, picture: 1, duration: 0.4, ease: "power2.out" }, MUSIC);
hear("lamp", MUSIC);
hear("music", MUSIC);
line.fromTo(eye, { ...along, shiftX: 0, shiftY: 0 }, { ...square, duration: 1.5, ease: "power3.inOut", immediateRender: false }, MUSIC + 0.1);
says(one("reveal"), bar(0, 1.2));
line.to(seen, { lit: 0.4, duration: 1 }, MUSIC + 0.8);

// Into its first notification, where a code has come.
const home = one("home-window");
gsap.set(home, { x: box.left, y: box.top, transformOrigin: "52.6% 43%" });
line.set(home, { autoAlpha: 1 }, MUSIC + 1.65);
line.to(home, { scale: 11, duration: 0.75, ease: "power3.in" }, bar(1) - 0.72).to(one("reveal"), { autoAlpha: 0, y: -160, duration: 0.45, ease: "leave" }, bar(1) - 0.72);
line.set(one("lit-part"), { autoAlpha: 1 }, bar(1) - 0.06).fromTo(one("lit-part"), { opacity: 0 }, { opacity: 1, duration: 0.12, ease: "none", immediateRender: false }, bar(1) - 0.06).set(home, { autoAlpha: 0 }, bar(1) + 0.1);

// From here on it is one long room, and the camera goes from place to place with the dot.
const world = { x: 0, y: 0, zoom: 1 };
const ball = { x: 300, y: 1300, wide: 1, high: 1 };
const PLACES: [number, number, number][] = [[1, 0, 0], [2, 2300, 0], [3, 2300, 1800], [4, 4600, 1800], [5, 4600, 0], [6, 6900, 0], [8, 6900, 1800], [9, 9200, 1800]];
for (const [n, x, y] of PLACES.slice(1)) {
  line.to(world, { x, y, duration: 0.86, ease: "power4.inOut" }, bar(n) - 0.52);
  line.to(world, { zoom: 0.86, duration: 0.43, ease: "power2.in" }, bar(n) - 0.52).to(world, { zoom: 1, duration: 0.6, ease: "power3.out" }, bar(n) - 0.09);
  hear("air", bar(n) - 0.42, 0.5);
}
/** The dot is thrown from where it is to a place, and lands there on time. */
function throwTo(x: number, y: number, at: number, long = 0.6) {
  const from = at - long;
  line.to(ball, { x, duration: long, ease: "power1.inOut" }, from).to(ball, { y, duration: long, ease: "back.in(1.2)" }, from)
    .to(ball, { high: 1.35, wide: 0.8, duration: long * 0.7, ease: "power1.in" }, from).to(ball, { high: 0.62, wide: 1.4, duration: 0.05, ease: "none" }, at - 0.03).to(ball, { high: 1, wide: 1, duration: 0.7, ease: "elastic.out(1,0.45)" }, at + 0.02);
  line.fromTo(one("wave"), { x, y, scale: 0.6, opacity: 0.9 }, { scale: 6, opacity: 0, duration: 0.9, ease: "power2.out", immediateRender: false }, at);
  hear("land", at, 1.3);
}
const tint = { r: 61, g: 220, b: 132 };
const colour = (r: number, g: number, b: number, at: number) => line.to(tint, { r, g, b, duration: 0.6, ease: "none" }, at);
gsap.set(one("wave"), { opacity: 0 });
gsap.set(film.querySelectorAll(".scene h2 > span"), { yPercent: 112 });

// Codes.
const heads = [...film.querySelectorAll<HTMLElement>(".scene > h2")];
says(heads[0], bar(1) + 0.02);
colour(90, 155, 255, bar(1) - 0.3);
// The small code on the screen has become this one: it goes on growing from there.
line.fromTo(one("digits"), { scale: 0.62, transformOrigin: "50% 50%" }, { scale: 1, duration: 1.1, immediateRender: false }, bar(1) - 0.1);
gsap.set(one("copied"), { autoAlpha: 0 });
throwTo(330, 934, bar(1, 2));
line.to(one("copy"), { scale: 0.92, duration: 0.07, ease: "power1.out" }, bar(1, 2)).to(one("copy"), { scale: 1, backgroundColor: "#3ddc84", duration: 0.6 }, bar(1, 2) + 0.07).set(one("copy-word"), { autoAlpha: 0 }, bar(1, 2) + 0.05).set(one("copied"), { autoAlpha: 1 }, bar(1, 2) + 0.05);
hear("copy", bar(1, 2));

// Chats.
says(heads[1], bar(2) + 0.02);
colour(255, 115, 80, bar(2) - 0.4);
line.fromTo(one("chats"), { x: 900, rotationY: -46, rotationX: 10 }, { x: 0, rotationY: -15, rotationX: 5, duration: 1.3, immediateRender: false }, bar(2) - 0.42).to(one("chats"), { x: -90, rotationY: -9, rotationX: 3, duration: BAR, ease: "none" }, bar(2) + 0.88);
throwTo(2300 + 1770, 220, bar(2, 1), 0.7);

// Calls: it rings till the dot answers.
says(heads[2], bar(3) + 0.02);
colour(255, 179, 64, bar(3) - 0.4);
gsap.set(one("talking"), { autoAlpha: 0 });
hear("buzz-3", bar(3), 0.55);
hear("buzz-3", bar(3, 1), 0.55);
for (const at of [bar(3), bar(3, 1)]) line.to(one("bar"), { keyframes: { x: [0, -7, 7, -6, 6, -5, 5, -3, 0], rotation: [0, -0.2, 0.2, -0.15, 0.15, 0] }, duration: 0.54, ease: "none" }, at);
throwTo(2300 + 1640, 1800 + 567, bar(3, 2));
line.to(one("bar"), { scale: 0.985, duration: 0.07, ease: "none" }, bar(3, 2)).to(one("bar"), { scale: 1, duration: 0.6 }, bar(3, 2) + 0.07).set(one("talking"), { autoAlpha: 1 }, bar(3, 2) + 0.04);
hear("copy", bar(3, 2));
colour(61, 220, 132, bar(3, 2));
throwTo(2300 + 1480, 1800 + 850, bar(3, 3), 0.55);

// Apps: one window a beat.
says(heads[3], bar(4) + 0.02);
all("app").forEach((window, i) => {
  line.fromTo(window, { y: -760, rotation: [-9, 12, -12, 9][i], autoAlpha: 0 }, { y: 0, rotation: 0, autoAlpha: 1, duration: 0.62, ease: "back.out(1.1)", immediateRender: true }, bar(4, i * 0.75) - 0.2);
  hear("down", bar(4, i * 0.75) - 0.02, 0.35);
});
throwTo(4600 + 1470, 1800 + 960, bar(4, 3));

// Photos: they come down the wall.
line.fromTo(all("photo"), { y: 1500, rotation: () => 0, scale: 0.7 }, { y: 0, scale: 1, duration: 1.05, stagger: { each: 0.018, from: "end" }, immediateRender: false }, bar(5) - 0.5).fromTo(one("wall"), { y: 90 }, { y: -110, duration: BAR + 0.6, ease: "none", immediateRender: false }, bar(5) - 0.5);
says(heads[4], bar(5) + 0.05);
throwTo(4600 + 1330, 950, bar(5, 2));

// Picked up after all: the dot is the finger, and the computer's pointer goes with it.
const PAD = { x: 1318, y: 211, wide: 394, high: 381 };
const finger = { x: 0.5, y: 0.5 };
says(heads[5], bar(6) + 0.02);
line.fromTo(one("hand"), { y: 1100, rotation: 14 }, { y: 0, rotation: 0, duration: 1.2, immediateRender: false }, bar(6) - 0.3);
throwTo(6900 + PAD.x + PAD.wide / 2, PAD.y + PAD.high / 2, bar(6, 1.5), 0.7);
hear("up", bar(6) - 0.1, 0.6);
for (const [x, y, at, long] of [[0.74, 0.3, 1.7, 0.75], [0.3, 0.68, 2.9, 0.8], [0.62, 0.42, 4.1, 0.75], [0.42, 0.24, 5.2, 0.7]] as const) line.to(finger, { x, y, duration: long * BEAT * 1.25, ease: "power2.inOut" }, bar(6, at)).to(ball, { x: 6900 + PAD.x + x * PAD.wide, y: PAD.y + y * PAD.high, duration: long * BEAT * 1.25, ease: "power2.inOut" }, bar(6, at));
hear("copy", bar(6, 6.4), 0.8);

// Plain.
all("plain").forEach((words, i) => { says(words, bar(8, i) + 0.02); hear("land", bar(8, i), 1.2); });
throwTo(6900 + 1760, 1800 + 960, bar(8, 3));

// Its name. The ring is there first; the dot comes round it, and is the i's.
const letters = [...film.querySelectorAll<SVGElement>("[data-letter]")];
line.fromTo(letters[0], { scale: 0.2, transformOrigin: "50% 50%", autoAlpha: 0 }, { scale: 1, autoAlpha: 1, duration: 0.9, immediateRender: true }, bar(9) - 0.25);
line.fromTo(letters.slice(1), { x: -26, autoAlpha: 0 }, { x: 0, autoAlpha: 1, duration: 0.8, stagger: 0.055, immediateRender: true }, bar(9, 0.5));
line.fromTo(one("end"), { autoAlpha: 0, y: 26 }, { autoAlpha: 1, y: 0, duration: 1, immediateRender: true }, bar(9, 2.4));
const placeOfDot = () => { const b = one<SVGCircleElement>("place").getBoundingClientRect(); const w = one("world").getBoundingClientRect(); return { x: b.left + b.width / 2 - w.left, y: b.top + b.height / 2 - w.top, size: b.width / 40 }; };
const final = placeOfDot();
throwTo(final.x, final.y, bar(9, 2), 0.95);
const big = { size: 1 };
line.to(big, { size: final.size, duration: 0.9, ease: "power2.inOut" }, bar(9, 2) - 0.95);

// And then it buzzes once more.
const back = bar(11);
line.to(one("lit-part"), { opacity: 0, duration: 0.5, ease: "none" }, back - 0.5).set(one("lit-part"), { autoAlpha: 0 }, back);
line.set(seen, { lit: 0, picture: 0, cross: 0, orb: 0, green: 0 }, back - 0.6).set(home, { autoAlpha: 0 }, back - 0.6);
shot(back - 0.55, LENGTH, { x: 0.05, y: 3.6, z: 2.75, atX: 0.05, atY: 0, atZ: 0.12, fov: 30, shiftX: 0, shiftY: 0 }, { x: 0.05, y: 3.4, z: 2.6, atX: 0.05, atY: 0, atZ: 0.12, fov: 30, shiftX: 0, shiftY: 0 });
buzz("message", LENGTH - 4.4);
says(one("last"), LENGTH - 3.1);
hear("lamp", LENGTH - 0.8, 1.2);
line.set(one("black"), { opacity: 1 }, LENGTH - 0.75);

// ---- One frame -----------------------------------------------------------------------------------------------

line.set({}, {}, LENGTH);
const [glow, dotAt, worldAt, pointer] = [one("glow"), one("dot"), one("world"), one("pointer")];
function draw(time: number) {
  line.seek(time, false);
  if (time < bar(1) + 0.2 || time > back - 0.7) drawDesk(time);
  const { x, y, zoom } = world;
  worldAt.style.transform = `translate(${960 - 960 * zoom - x * zoom}px, ${540 - 540 * zoom - y * zoom}px) scale(${zoom})`;
  dotAt.style.transform = `translate(${ball.x}px, ${ball.y}px) scale(${ball.wide * big.size}, ${ball.high * big.size})`;
  glow.style.transform = `translate(${960 + (ball.x - x - 960) * zoom}px, ${540 + (ball.y - y - 540) * zoom}px)`;
  glow.style.setProperty("--tint", `rgb(${tint.r} ${tint.g} ${tint.b})`);
  pointer.style.transform = `translate(${finger.x * 960}px, ${finger.y * 400}px)`;
}

/** The film's words and when they stand, by where they are in the site's copy: the captions of every language come from them. */
const captions = [
  ["gate.when", 0.7, 3.1], ["story.message", 4.55, 7], ["story.code", 7.95, 10.2], ["story.call", 11.2, 13.7], ["story.know", 14.35, 16.7], ["story.let", 17.35, 19.7], ["reveal.title", bar(0, 1.2), bar(1) - 0.3],
  ...[0, 1, 2, 3, 4].map((n) => [`film.things.${n}`, bar(n + 1), bar(n + 2) - 0.3]), ["film.pick", bar(6), bar(8) - 0.3], ...[0, 1, 2].map((n) => [`plain.lines.${n}`, bar(8, n), n === 2 ? bar(9) - 0.3 : bar(8, n + 1)]),
  ["film.end", bar(9, 2.4), bar(11) - 0.3], ["hero.replies.0", LENGTH - 3.1, LENGTH - 0.75],
];

const ready = Promise.all([new TextureLoader().loadAsync(film.dataset.home!).then((texture) => desk.setScreen(texture)), document.fonts.load("560 100px 'Funnel Display Variable'"), document.fonts.load("400 20px 'Funnel Sans Variable'"), ...[...document.images].map((image) => image.decode().catch(() => undefined))]).then(() => draw(0));
Object.assign(window, { film: { length: LENGTH, draw, sounds, captions, ready } });

// Without a tool to draw it, it plays by itself: ?at=12 starts there.
if (!location.search.includes("still")) void ready.then(() => { const from = performance.now() / 1000 - Number(new URLSearchParams(location.search).get("at") ?? 0); gsap.ticker.add(() => draw(Math.min(LENGTH, performance.now() / 1000 - from))); });
