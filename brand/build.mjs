// Draws Orither's mark and wordmark from their measures, so that no two files of them ever differ:
//
//     node brand/build.mjs
//
// The pictures (png/) need rsvg-convert. Everything is on the mark's own grid, 48 units to a side.

import { execFileSync } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));

export const GREEN = "#3ddc84";
export const GROUND = "#171717";
export const INK = "#ebebeb";

const n = (value) => String(Number(value.toFixed(3)));
const circle = (x, y, r) => `M${n(x - r)} ${n(y)}a${n(r)} ${n(r)} 0 1 0 ${n(2 * r)} 0a${n(r)} ${n(r)} 0 1 0 ${n(-2 * r)} 0Z`;

/* The mark. The ring stops short of the dot, and what is between them is a real hole. */
const RING = { x: 23, y: 25, out: 20, in: 13 };
const DOT = { x: 38.5, y: 9.5, r: 6.5 };
const GAP = 1.5;

/** Where two circles cross, seen from the first. */
function crossings(a, ra, b, rb) {
  const [dx, dy] = [b.x - a.x, b.y - a.y];
  const d = Math.hypot(dx, dy);
  const along = (ra * ra - rb * rb + d * d) / (2 * d);
  const across = Math.sqrt(ra * ra - along * along);
  const at = (side) => [a.x + (along * dx - side * across * dy) / d, a.y + (along * dy + side * across * dx) / d];
  return [at(-1), at(1)];
}

function markRing() {
  const bite = DOT.r + GAP;
  const [outA, outB] = crossings(RING, RING.out, DOT, bite);
  const inside = Math.hypot(DOT.x - RING.x, DOT.y - RING.y) - bite < RING.in;
  if (inside) throw new Error("the dot would cut the ring through");
  // Round the ring the long way, back along the bite, and the hole in the middle.
  return `M${n(outB[0])} ${n(outB[1])}A${RING.out} ${RING.out} 0 1 1 ${n(outA[0])} ${n(outA[1])}A${bite} ${bite} 0 0 0 ${n(outB[0])} ${n(outB[1])}Z${circle(RING.x, RING.y, RING.in)}`;
}
export const mark = { ring: markRing(), dot: circle(DOT.x, DOT.y, DOT.r) };

/* The wordmark: the ring is its O, the dot is the dot of its i, and every stem is as thick as the ring. */
const STEM = 7;
const BAR = 6.4; // Level strokes look heavier than upright ones.
const BASE = 48;
const LOW = 29; // How tall the small letters are.
const TOP = BASE - LOW;
const WORD_TOP = TOP - 3 - 2 * DOT.r; // Where the dot of the i ends. Round letters go half a unit under the line.

function letterR(x) {
  const [arm, fillet] = [16.4, 6.5];
  return { d: `M${n(x)} ${TOP}H${n(x + arm)}V${n(TOP + BAR)}H${n(x + STEM + fillet)}a${fillet} ${fillet} 0 0 0 ${-fillet} ${fillet}V${BASE}H${n(x)}Z`, wide: arm };
}
function letterI(x) {
  const at = x + DOT.r;
  return { d: `M${n(at - STEM / 2)} ${TOP}h${STEM}V${BASE}h${-STEM}Z`, dot: { x: at, y: TOP - DOT.r - 3, r: DOT.r }, wide: DOT.r * 2 };
}
function letterT(x) {
  const [left, right, up, foot] = [4.6, 6.2, 37.5, 5];
  const stem = x + left;
  const end = stem + STEM + right;
  return {
    d: `M${n(stem)} ${n(BASE - up)}h${STEM}V${TOP}H${n(end)}v${BAR}H${n(stem + STEM)}V${n(BASE - BAR - foot)}a${foot} ${foot} 0 0 0 ${foot} ${foot}H${n(end)}v${BAR}H${n(stem + STEM + foot)}a${n(foot + STEM)} ${n(foot + BAR)} 0 0 1 ${-(foot + STEM)} ${-(foot + BAR)}V${n(TOP + BAR)}H${n(x)}v${-BAR}H${n(stem)}Z`,
    wide: left + STEM + right,
  };
}
function letterH(x) {
  const wide = 24.6;
  const out = (wide - STEM + 2) / 2;
  const inner = (wide - 2 * STEM) / 2;
  const crown = TOP - 0.5; // Round tops go a little over, or they look low.
  return {
    d: `M${n(x)} ${BASE - 42}h${STEM}V${n(TOP + 2.7)}Q${n(x + STEM + 3.2)} ${n(crown)} ${n(x + wide - out)} ${n(crown)}A${n(out)} ${n(out)} 0 0 1 ${n(x + wide)} ${n(crown + out)}V${BASE}h${-STEM}V${n(crown + BAR + inner)}a${n(inner)} ${n(inner)} 0 0 0 ${n(-2 * inner)} 0V${BASE}H${n(x)}Z`,
    wide,
  };
}
function letterE(x) {
  const out = LOW / 2 + 0.5;
  const inner = out - STEM + 0.2;
  const [cx, cy] = [x + out, BASE - LOW / 2];
  const [barTop, barEnd] = [cy - 2.4, cy - 2.4 + 5.8];
  const open = (40 * Math.PI) / 180;
  const at = (r, angle) => `${n(cx + r * Math.cos(angle))} ${n(cy + r * Math.sin(angle))}`;
  const reach = (r, y) => Math.sqrt(r * r - (y - cy) ** 2);
  return {
    d: `M${n(cx + reach(out, barEnd))} ${n(barEnd)}A${n(out)} ${n(out)} 0 1 0 ${at(out, open)}L${at(inner, open)}A${n(inner)} ${n(inner)} 0 0 1 ${n(cx - reach(inner, barEnd))} ${n(barEnd)}ZM${n(cx - reach(inner, barTop))} ${n(barTop)}A${n(inner)} ${n(inner)} 0 0 1 ${n(cx + reach(inner, barTop))} ${n(barTop)}Z`,
    wide: out * 2,
  };
}

function word() {
  let x = 40;
  const letters = [`${circle(20, 28, 20)}${circle(20, 28, 13)}`];
  let dot;
  // The space before each letter, by eye: open sides stand closer.
  for (const [make, before] of [[letterR, 5.6], [letterI, 1.3], [letterT, 1.7], [letterH, 4.6], [letterE, 4.4], [letterR, 4.8]]) {
    const letter = make(x + before);
    letters.push(letter.d);
    if (letter.dot) dot = letter.dot;
    x += before + letter.wide;
  }
  return { letters, dot, wide: x, top: WORD_TOP, base: BASE };
}
export const wordmark = word();

const svg = (box, body, label = "Orither") => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${box}" role="img" aria-label="${label}">${body}</svg>\n`;
const path = (d, fill) => `<path fill="${fill}" fill-rule="evenodd" d="${d}"/>`;

const markOf = (ring, dot) => svg("0 0 48 48", path(mark.ring, ring) + path(mark.dot, dot));
const wordOf = (ink, dot) => svg(`0 ${WORD_TOP} ${n(wordmark.wide)} ${n(BASE + 0.5 - WORD_TOP)}`, path(wordmark.letters.join(""), ink) + path(circle(wordmark.dot.x, wordmark.dot.y, wordmark.dot.r), dot));
const icon = (plate) =>
  svg("0 0 1024 1024", `<defs><linearGradient id="plate" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#262626"/><stop offset="1" stop-color="${GROUND}"/></linearGradient></defs>${plate}<g transform="translate(190.25 209.75) scale(13)">${path(mark.ring, GREEN)}${path(mark.dot, GREEN)}</g>`);

export const files = {
  "mark.svg": markOf(GREEN, GREEN),
  "mark-white.svg": markOf("#ffffff", "#ffffff"),
  "mark-black.svg": markOf("#000000", "#000000"),
  "wordmark-on-dark.svg": wordOf(INK, GREEN),
  "wordmark-on-light.svg": wordOf(GROUND, "#1fae60"),
  "wordmark-white.svg": wordOf("#ffffff", "#ffffff"),
  "wordmark-black.svg": wordOf("#000000", "#000000"),
  "icon.svg": icon(`<rect x="60" y="60" width="904" height="904" rx="204" fill="url(#plate)"/>`),
  "icon-square.svg": icon(`<rect width="1024" height="1024" fill="url(#plate)"/>`),
};

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  for (const folder of ["svg", "png"]) {
    rmSync(join(here, folder), { recursive: true, force: true });
    mkdirSync(join(here, folder), { recursive: true });
  }
  for (const [name, text] of Object.entries(files)) {
    const from = join(here, "svg", name);
    writeFileSync(from, text);
    const size = name.startsWith("wordmark") ? ["-w", "2400"] : ["-w", "1024"];
    execFileSync("rsvg-convert", [...size, "-o", join(here, "png", name.replace(".svg", ".png")), from]);
  }
  // For whoever draws them as shapes: the website, the film.
  writeFileSync(join(here, "shapes.json"), `${JSON.stringify({ mark: { ...mark, box: 48, ringAt: RING, dotAt: DOT }, wordmark: { ...wordmark, letters: wordmark.letters } }, null, 2)}\n`);
  console.log(Object.keys(files).join("\n"));
}
