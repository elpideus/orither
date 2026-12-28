// The opening's lines in every language, as they stand on the desk.
//   node tools/lines.mjs <out folder> [1440x810] [locales...]
import { mkdirSync } from "node:fs";
import { chromium } from "playwright-core";
const [out, size = "1440x810", ...only] = process.argv.slice(2);
const [width, height] = size.split("x").map(Number);
mkdirSync(out, { recursive: true });
const phone = width < 800;
const browser = await chromium.launch({ executablePath: "/usr/bin/chromium", args: ["--use-angle=gl", "--enable-gpu", "--ignore-gpu-blocklist", "--mute-audio"] });
const todo = only.length ? only : ["en", "it", "de", "fr", "es", "es-419", "pt-br", "pt-pt", "nl", "pl"];
const work = async () => {
  for (let locale; (locale = todo.shift()); ) {
    const page = await browser.newPage({ viewport: { width, height }, hasTouch: phone, isMobile: phone });
    await page.addInitScript(() => sessionStorage.setItem("played", "1"));
    await page.goto(`http://localhost:4321/${locale === "en" ? "" : locale}`);
    await page.waitForSelector("html[data-desk]");
    for (const [i, part] of [0, 0.09, 0.18, 0.27, 0.36, 0.45, 1].entries()) {
      await page.evaluate((part) => window.scrollTo({ top: Math.round(part * (document.querySelector("[data-story]").offsetHeight - innerHeight)), behavior: "instant" }), part);
      await page.waitForTimeout(i === 6 ? 1500 : 1000);
      await page.screenshot({ path: `${out}/${locale}-${i}.jpg`, type: "jpeg", quality: 80 });
    }
    await page.close();
  }
};
await Promise.all([work(), work(), work()]);
await browser.close();
