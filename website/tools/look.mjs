// Takes pictures of the pages as they are at given places.
//   node tools/look.mjs <out folder> [--at http://localhost:4321/] [--size 1440x810] [--story 0,0.1,0.5] [--sections [--part 1/3]] [--touch] [--still]
import { mkdirSync } from "node:fs";
import { chromium } from "playwright-core";

const [out, ...rest] = process.argv.slice(2);
const flag = (name, otherwise) => (rest.includes(`--${name}`) ? (rest[rest.indexOf(`--${name}`) + 1] ?? true) : otherwise);
const [width, height] = flag("size", "1440x810").split("x").map(Number);
mkdirSync(out, { recursive: true });
const browser = await chromium.launch({ executablePath: "/usr/bin/chromium", args: ["--use-angle=gl", "--enable-gpu", "--ignore-gpu-blocklist"] });
const context = await browser.newContext({ viewport: { width, height }, hasTouch: rest.includes("--touch"), isMobile: rest.includes("--touch"), ...(rest.includes("--touch") ? { userAgent: "Mozilla/5.0 (Linux; Android 16; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Mobile Safari/537.36" } : {}), reducedMotion: rest.includes("--still") ? "reduce" : "no-preference" });
const page = await context.newPage();
page.on("console", (m) => ["error", "warning"].includes(m.type()) && console.log(m.type(), m.text().slice(0, 500)));
page.on("pageerror", (e) => console.log("page error:", e.message));
page.on("requestfailed", (r) => console.log("failed:", r.url()));
await page.addInitScript(() => sessionStorage.setItem("played", "1"));
await page.goto(flag("at", "http://localhost:4321/"), { waitUntil: "load" });
if (!rest.includes("--still")) await page.waitForFunction(() => document.documentElement.hasAttribute("data-desk") || !document.querySelector("[data-story]"), null, { timeout: 15000 }).catch(() => console.log("the desk never came"));
const go = (y) => page.evaluate((to) => window.scrollTo({ top: to, behavior: "instant" }), y);
const places = flag("story");
if (places) {
  const long = await page.evaluate(() => { const s = document.querySelector("[data-story]"); return s.offsetHeight - innerHeight; });
  for (const p of places.split(",").map(Number)) {
    await go(p * long);
    await page.waitForTimeout(1000);
    await page.screenshot({ path: `${out}/story-${String(Math.round(p * 1000)).padStart(4, "0")}.png` });
  }
}
if (rest.includes("--sections")) {
  const tops = await page.evaluate(() => [...document.querySelectorAll("main > section:not([data-story]), main > header, body > footer")].map((s) => ({ name: s.classList[1] ?? s.classList[0], top: s.getBoundingClientRect().top + scrollY, high: s.offsetHeight })));
  let n = 0;
  const [part, parts] = String(flag("part", "1/1")).split("/").map(Number);
  for (const { name, top, high } of tops) {
    if (n % parts !== part - 1) { n++; continue; }
    await go(Math.max(0, top + Math.min(0, (high - height) / 2) + (high > height ? Math.min(high - height, height * 0.12) : 0)));
    await page.waitForTimeout(1600);
    await page.screenshot({ path: `${out}/s${String(n++).padStart(2, "0")}-${name}.png` });
  }
  console.log("wide", await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), tops.map(({ name, high }) => `${name} ${high}`).join(", "));
}
await browser.close();
