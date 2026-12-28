// Directs the desk: the scroll moves the camera and the light, time makes the phone buzz, and a hand lifts it.

import { TextureLoader, Vector3 } from "three";
import { gsap, ScrollTrigger, touch } from "../motion/clock";
import { whenPlayed } from "../motion/gate";
import { pickUp } from "../motion/picked";
import { buzzSound, play } from "../motion/sound";
import { beatsBetween, buzzAt, BUZZES, type Kind } from "./buzz";
import { Desk, PHONE, SCREEN } from "./desk";

interface Parts {
  story: HTMLElement; stage: HTMLElement; canvas: HTMLCanvasElement; grip: HTMLButtonElement; reply: HTMLElement;
  /** Where the computer's screen ends up, as a real picture on the page. */
  window: HTMLElement; picture: string; replies: readonly string[];
  /** What else feels a buzz of this length. */
  shake: (long: number) => void;
}

/** Where each line of the story stands, as a part of its whole scroll. One turn of the wheel goes from one to the next; from the last on, the light goes with the scroll. */
export const STOPS = { hero: 0, message: 0.09, code: 0.18, call: 0.27, know: 0.36, let: 0.45 } as const;
export const MARKS = { cross: 0.465, lit: 0.78, end: 1 } as const;
/** From one line to the next. */
export const STEP = 0.09;

const MAX_LIFT = 0.62;

export async function tell({ story, stage, canvas, grip, reply, window: frame, picture, replies, shake: tremble }: Parts) {
  const desk = new Desk(canvas, { ratio: Math.min(devicePixelRatio, touch() ? 1.5 : 1.75) });
  // For the pictures that tools/stills.mjs takes.
  if (import.meta.env.DEV) Object.assign(window, { desk });
  const { state } = desk;
  const tall = () => innerHeight > innerWidth;
  desk.setScreen(await new TextureLoader().loadAsync(picture));

  // What the scroll decides. The rest is added to it at every frame.
  const plan = { x: 0, z: 0, turn: 0.42, quiet: 0, cross: 0, lit: 0, picture: 0, near: 0, key: 1 };
  let kind: Kind = "message";
  let since = -1;
  let playing = false;
  whenPlayed(() => { playing = true; since = -0.9; });
  let creep = 0;
  /** 1 while the pointer or the keyboard is on the phone: it rises towards them, and its light comes out. */
  let near = 0;
  const lean = { x: 0, y: 0 };
  const hand = { held: false, lift: 0, roll: 0, pitch: 0, wantLift: 0, wantRoll: 0, wantPitch: 0, fall: 0 };

  const line = gsap.timeline({ defaults: { ease: "none" }, scrollTrigger: { trigger: story, start: "top top", end: "bottom bottom", scrub: 0.6, invalidateOnRefresh: true } });
  line
    .to(plan, { quiet: 1, duration: STEP * 0.7, ease: "power1.inOut" }, STOPS.let - STEP * 0.7)
    .to(plan, { cross: 1, duration: MARKS.lit - MARKS.cross, ease: "sine.inOut" }, MARKS.cross)
    .to(plan, { lit: 1, picture: 1, duration: 0.05, ease: "power2.out" }, MARKS.lit - 0.02)
    .to(plan, { near: 1, duration: MARKS.end - MARKS.lit - 0.03, ease: "power2.inOut" }, MARKS.lit + 0.01)
    .set({}, {}, 1);

  const beat = (next: Kind) => {
    if (next === kind) return;
    kind = next;
    since = -0.15;
  };
  for (const [name, from, to] of [["message", 0, STOPS.code - STEP / 2], ["code", STOPS.code - STEP / 2, STOPS.call - STEP / 2], ["call", STOPS.call - STEP / 2, 1]] as const)
    ScrollTrigger.create({ trigger: story, start: () => `top+=${from * (story.offsetHeight - innerHeight)} top`, end: () => `top+=${to * (story.offsetHeight - innerHeight)} top`, onToggle: ({ isActive }) => isActive && beat(name) });

  // A hand on it. The grip is a button over the phone, so a keyboard can lift it too.
  let from = { x: 0, y: 0 };
  let counted = 0;
  const lift = (event: PointerEvent) => {
    if (plan.quiet > 0.5) return;
    grip.setPointerCapture(event.pointerId);
    hand.held = true;
    play("up");
    from = { x: event.clientX, y: event.clientY };
    hand.wantLift = 0.12;
  };
  const move = (event: PointerEvent) => {
    if (!hand.held) return;
    const [dx, dy] = [(event.clientX - from.x) / innerHeight, (event.clientY - from.y) / innerHeight];
    hand.wantLift = Math.min(MAX_LIFT, 0.12 + Math.hypot(dx, dy) * 1.5);
    hand.wantRoll = Math.max(-0.5, Math.min(0.5, dx * 1.6));
    hand.wantPitch = Math.max(-0.5, Math.min(0.5, dy * 1.4));
  };
  const drop = () => {
    if (!hand.held) return;
    hand.held = false;
    hand.wantLift = hand.wantRoll = hand.wantPitch = 0;
    pickUp();
    reply.textContent = replies[counted++ % replies.length];
    gsap.fromTo(reply, { autoAlpha: 0, y: 12 }, { autoAlpha: 1, y: 0, duration: 0.5, delay: 0.22, overwrite: true });
    gsap.to(reply, { autoAlpha: 0, duration: 0.4, delay: 2.6, ease: "leave" });
  };
  grip.addEventListener("pointerdown", lift);
  grip.addEventListener("pointermove", move);
  grip.addEventListener("pointerup", drop);
  grip.addEventListener("pointercancel", drop);
  let over = false;
  grip.addEventListener("pointerenter", ({ pointerType }) => { over = pointerType === "mouse"; });
  grip.addEventListener("pointerleave", () => { over = false; });
  grip.addEventListener("pointermove", ({ offsetX, offsetY }) => Object.assign(lean, { x: offsetX / grip.clientWidth - 0.5, y: offsetY / grip.clientHeight - 0.5 }));
  grip.addEventListener("click", ({ detail }) => {
    if (detail || plan.quiet > 0.5) return;
    hand.held = true;
    play("up");
    hand.wantLift = 0.34;
    hand.wantRoll = 0.18;
    gsap.delayedCall(0.8, drop);
  });

  const at = new Vector3();
  const mix = (a: number, b: number, t: number) => a + (b - a) * t;
  let time = 0;
  let heard = 0;

  const size = () => {
    desk.resize(stage.clientWidth, stage.clientHeight);
    ScrollTrigger.refresh();
  };
  const watch = new ResizeObserver(size);
  watch.observe(stage);

  function draw(_: number, step: number) {
    const dt = Math.min(0.05, step / 1000);
    time += dt;
    const before = since;
    if (playing) since += dt;

    // The buzz. A call goes on till the light has left.
    const { shake, light } = buzzAt(kind, since);
    const loud = 1 - plan.quiet;
    for (const { long } of beatsBetween(kind, before, since)) {
      if (loud < 0.5 || hand.lift > 0.02) continue;
      desk.ripple(time, kind === "call" ? 1.1 : 0.8);
      buzzSound(long);
      tremble(long);
      creep += (Math.random() - 0.42) * 0.012;
    }
    near += (Number((over || grip.matches(":focus-visible")) && !hand.held && !grip.disabled) - near) * (1 - Math.exp(-dt * 9));
    const peek = near < 0.002 ? 0 : near;

    // The hand: quick to follow, and what it lets go falls.
    if (hand.held) {
      hand.fall = 0;
      hand.lift += (hand.wantLift - hand.lift) * (1 - Math.exp(-dt * 12));
    } else if (hand.lift > 0) {
      hand.fall += dt * 7.5;
      hand.lift -= hand.fall * dt;
      if (hand.lift <= 0) {
        const speed = hand.fall;
        hand.lift = speed > 0.9 ? 1e-4 : 0;
        hand.fall = speed > 0.9 ? -speed * 0.2 : 0;
        if (speed > 0.5) {
          desk.ripple(time, Math.min(1.8, speed * 0.7));
          play("down", Math.min(1, speed / 2.4));
        }
      }
    }
    const follow = 1 - Math.exp(-dt * (hand.held ? 10 : 22));
    hand.roll += (hand.wantRoll - hand.roll) * follow;
    hand.pitch += (hand.wantPitch - hand.pitch) * follow;

    const upright = tall();
    const home = upright ? { x: 0, z: 0.1, turn: 0.2 } : { x: 0.7, z: 0.14, turn: 0.42 };
    Object.assign(state.phone, { x: home.x + creep, z: home.z, turn: home.turn + creep * 1.6, lift: hand.lift + peek * 0.085, roll: hand.roll + peek * lean.x * 0.2, pitch: hand.pitch + peek * (0.05 + lean.y * 0.12) });
    state.buzz = hand.lift > 0.02 ? 0 : shake * loud * (1 - peek);
    // While it is in the hand, its screen is on.
    const { r, g, b } = BUZZES[kind].light;
    stage.style.setProperty("--light", Math.max(light, Math.min(1, hand.lift * 4), peek, plan.quiet).toFixed(3));
    const green = plan.quiet;
    // One light goes out before the other comes on: between them there is no yellow.
    const [own, orither] = [Math.max(0, 1 - green * 2.4), Math.max(0, (green - 0.45) / 0.55)];
    const ours = orither * (1 - Math.min(1, plan.cross * 5));
    Object.assign(state.light, orither ? { r: 0.12, g: 1, b: 0.42, power: ours } : { r, g, b, power: Math.max(light, Math.min(1, hand.lift * 6), peek * 0.9) * own * 1.35 });

    // The light leaves the phone, crosses the desk and climbs to the screen.
    const c = plan.cross;
    // It is heard leaving, and again as the screen comes on.
    const part = plan.lit > 0.4 ? 2 : c > 0.03 ? 1 : 0;
    if (part > heard) play(part === 1 ? "light" : "lamp");
    heard = part;
    const edge = PHONE.long / 2;
    const start = { x: state.phone.x - Math.sin(state.phone.turn) * edge, z: state.phone.z - Math.cos(state.phone.turn) * edge };
    const rise = Math.max(0, (c - 0.72) / 0.28);
    Object.assign(state.orb, {
      x: mix(start.x, 0, c) + Math.sin(c * Math.PI) * -0.5,
      y: 0.045 + rise * rise * (SCREEN.y - 0.05),
      z: mix(start.z, SCREEN.z + 0.05, 1 - (1 - c) ** 1.4),
      power: Math.min(1, c * 14) * (1 - plan.lit),
      size: 1,
    });
    Object.assign(state.screen, { power: plan.lit * (1 - plan.near * 0.6), picture: plan.picture });
    state.key = plan.key;

    // The camera: down on the phone, then along with the light, then square to the screen where the page has it.
    const fov = upright ? 40 : 30;
    const above = upright ? { x: 0, y: 4.6, z: 2.5, atX: 0, atY: 0, atZ: 0.05 } : { x: 0.05, y: 3.5, z: 2.7, atX: 0.05, atY: 0, atZ: 0.12 };
    const along = { x: -0.55, y: 2, z: upright ? 7.4 : 5, atX: 0.1, atY: upright ? 1.25 : 1.02, atZ: -1.7 };
    const box = frame.getBoundingClientRect();
    const room = stage.getBoundingClientRect();
    const far = desk.distanceFor(box.height / room.height, fov);
    const square = { x: 0, y: SCREEN.y, z: SCREEN.z + far, atX: 0, atY: SCREEN.y, atZ: SCREEN.z };
    const [go, close] = [plan.cross, plan.near];
    const camera = state.camera;
    for (const key of ["x", "y", "z", "atX", "atY", "atZ"] as const) camera[key] = mix(mix(above[key], along[key], go), square[key], close);
    camera.fov = fov;
    camera.shiftX = close * ((box.left + box.width / 2 - room.left) / room.width - 0.5);
    camera.shiftY = close * ((box.top + box.height / 2 - room.top) / room.height - 0.5);

    desk.computer.visible = plan.cross > 0.002;
    desk.render(time);

    // The grip lies over the phone, and as it does: from one end to the other and from side to side.
    const onPage = (x: number, z: number) => {
      desk.body.localToWorld(at.set(x, PHONE.thick / 2, z)).project(desk.camera);
      return { x: ((at.x + 1) / 2) * room.width, y: ((1 - at.y) / 2) * room.height };
    };
    const [head, foot, left, right] = [onPage(0, -edge), onPage(0, edge), onPage(-PHONE.wide / 2, 0), onPage(PHONE.wide / 2, 0)];
    const long = Math.hypot(head.x - foot.x, head.y - foot.y);
    const wide = (long * PHONE.wide) / PHONE.long;
    const middle = { x: (head.x + foot.x) / 2, y: (head.y + foot.y) / 2 };
    Object.assign(grip.style, { width: `${wide}px`, height: `${long}px`, borderRadius: `${(long * PHONE.corner) / PHONE.long * 1.25}px` });
    grip.style.transform = `matrix(${(right.x - left.x) / wide}, ${(right.y - left.y) / wide}, ${(foot.x - head.x) / long}, ${(foot.y - head.y) / long}, ${middle.x - wide / 2}, ${middle.y - long / 2})`;
    grip.disabled = plan.quiet > 0.5;
  }

  const visible = ScrollTrigger.create({ trigger: story, start: "top bottom", end: "bottom top", onToggle: ({ isActive }) => (isActive ? gsap.ticker.add(draw) : gsap.ticker.remove(draw)) });
  size();
  if (visible.isActive) gsap.ticker.add(draw);
  /** The hand opens without having picked anything up: it was only passing. */
  const letGo = () => {
    hand.held = false;
    hand.wantLift = hand.wantRoll = hand.wantPitch = 0;
  };
  return { desk, plan, letGo };
}
