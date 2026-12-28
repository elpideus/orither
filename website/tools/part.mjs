// One part of a page as a visitor sees it: node tools/part.mjs <out folder> <selector> [--at address] [--scroll part of its own height past the top]
import { chromium } from "playwright-core";
const [out, selector, ...rest] = process.argv.slice(2);
const at = rest.includes("--at") ? rest[rest.indexOf("--at") + 1] : "http://localhost:4321/";
const browser = await chromium.launch({ executablePath: "/usr/bin/chromium", args: ["--use-angle=gl", "--enable-gpu", "--ignore-gpu-blocklist"] });
await Promise.all([["wide", { width: 1440, height: 810 }, false], ["tall", { width: 390, height: 844 }, true]].map(async ([name, viewport, phone]) => {
  const page = await browser.newPage({ viewport, isMobile: phone, hasTouch: phone });
  page.on("console", (m) => ["error", "warning"].includes(m.type()) && console.log(m.text().slice(0, 300)));
  page.on("pageerror", (e) => console.log("page error:", e.message));
  await page.addInitScript(() => sessionStorage.setItem("played", "1"));
  await page.goto(at);
  await page.waitForTimeout(900);
  const high = await page.evaluate((what) => { const box = document.querySelector(what).getBoundingClientRect(); scrollTo(0, box.top + scrollY - Math.max(0, (innerHeight - box.height) / 2)); return box.height; }, selector);
  for (let n = 0; n < Math.min(4, Math.ceil(high / viewport.height - 0.15)); n++) {
    if (n) await page.evaluate(() => scrollBy(0, innerHeight * 0.85));
    await page.waitForTimeout(1700);
    await page.screenshot({ path: `${out}/${name}-${n}.png` });
  }
}));
await browser.close();
