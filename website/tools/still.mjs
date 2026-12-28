// The top of the page as it is without motion and without scripts: node tools/still.mjs <out folder> [address]
import { chromium } from "playwright-core";
const [out, at = "http://localhost:4321/"] = process.argv.slice(2);
const browser = await chromium.launch({ executablePath: "/usr/bin/chromium" });
await Promise.all([["wide", { width: 1440, height: 810 }], ["tall", { width: 390, height: 844 }]].map(async ([name, viewport]) => {
  const page = await browser.newPage({ viewport, reducedMotion: "reduce" });
  page.on("console", (m) => m.type() === "error" && console.log(m.text()));
  await page.goto(at);
  await page.waitForTimeout(500);
  const long = await page.evaluate(() => document.querySelector("[data-story]").offsetHeight);
  await page.evaluate(() => { for (const img of document.images) img.loading = "eager"; });
  await page.waitForTimeout(500);
  await page.screenshot({ path: `${out}/${name}.png`, fullPage: true, clip: { x: 0, y: 0, width: viewport.width, height: long } });
}));
const plain = await browser.newPage({ viewport: { width: 1440, height: 810 }, javaScriptEnabled: false });
await plain.goto(at);
await plain.screenshot({ path: `${out}/plain.png` });
await browser.close();
