// Walks through the gate as a visitor would, with pictures, and lists every sound the page plays.
//   node tools/gate.mjs <out folder> [--at http://localhost:4321/] [--size 1440x810] [--touch] [--silent]
import { mkdirSync } from "node:fs";
import { chromium } from "playwright-core";

const [out, ...rest] = process.argv.slice(2);
const flag = (name, otherwise) => (rest.includes(`--${name}`) ? (rest[rest.indexOf(`--${name}`) + 1] ?? true) : otherwise);
const [width, height] = flag("size", "1440x810").split("x").map(Number);
mkdirSync(out, { recursive: true });
const browser = await chromium.launch({ executablePath: "/usr/bin/chromium", args: ["--use-angle=gl", "--enable-gpu", "--ignore-gpu-blocklist", "--mute-audio"] });
const context = await browser.newContext({ viewport: { width, height }, hasTouch: rest.includes("--touch"), isMobile: rest.includes("--touch"), locale: flag("locale", "en-GB") });
const page = await context.newPage();
page.on("console", (m) => console.log(m.type(), m.text().slice(0, 300)));
page.on("pageerror", (e) => console.log("page error:", e.message));
page.on("requestfailed", (r) => console.log("failed:", r.url()));
await page.addInitScript(() => {
  const start = AudioBufferSourceNode.prototype.start;
  window.played = [];
  AudioBufferSourceNode.prototype.start = function (...all) { window.played.push(`${(performance.now() / 1000).toFixed(2)}s ${this.buffer.duration.toFixed(2)}s long${this.loop ? " (loops)" : ""}`); return start.apply(this, all); };
});
const began = Date.now();
const shot = (name) => page.screenshot({ path: `${out}/${name}.png` });
await page.goto(flag("at", "http://localhost:4321/"), { waitUntil: "commit" });
await page.waitForSelector("[data-gated] [data-gate]", { timeout: 9000 });
await shot("1-loading");
await page.waitForSelector("[data-ready]", { timeout: 9000 });
console.log("ready after", Date.now() - began, "ms");
await page.waitForTimeout(900);
await shot("2-ready");
await page.hover("[data-play]");
await page.waitForTimeout(600);
await shot("3-hover");
await page.click(rest.includes("--silent") ? "[data-silent]" : "[data-play]");
for (const [i, wait] of [350, 350, 450, 700].entries()) { await page.waitForTimeout(wait); await shot(`4-goes-${i}`); }
await page.waitForTimeout(2300);
await shot("5-cue");
await page.waitForTimeout(600);
await shot("6-cue");
await page.click("[data-cue]");
await page.waitForTimeout(3200);
await shot("7-after-the-cue");
console.log("sound button:", await page.textContent("[data-sound]"), "| gate left:", await page.locator("[data-gate]").count(), "| at", await page.evaluate(() => Math.round(scrollY)));
for (let i = 0; i < 60; i++) { await page.mouse.wheel(0, 130); await page.waitForTimeout(60); }
await page.waitForTimeout(2500);
await shot("8-in-the-light");
console.log((await page.evaluate(() => window.played)).join("\n"));
await browser.close();
