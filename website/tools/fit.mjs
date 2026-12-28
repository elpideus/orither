// Does every language fit? Opens each page at a size and reports text that is wider than its place, or than the page.
//   node tools/fit.mjs <out folder> [--size 390x844] [--which home] [locales...]
import { mkdirSync } from "node:fs";
import { chromium } from "playwright-core";
const args = process.argv.slice(2);
const flag = (name, or) => { const i = args.indexOf(`--${name}`); return i < 0 ? or : args.splice(i, 2)[1]; };
const at = flag("at", "http://localhost:4321");
const [width, height] = flag("size", "390x844").split("x").map(Number);
const which = flag("which", "home");
const [out, ...only] = args;
mkdirSync(out, { recursive: true });
const browser = await chromium.launch({ executablePath: "/usr/bin/chromium", args: ["--use-angle=gl", "--enable-gpu", "--ignore-gpu-blocklist"] });
const maps = await (await fetch(`${at}/sitemap.xml`)).text();
const urls = [...maps.matchAll(/<loc>[^<]*?\/\/[^/]+(\/[^<]*)<\/loc>/g)].map((m) => m[1]);
// The sitemap has home, features and brand of each language, in this order.
const kinds = ["home", "features", "brand"];
await Promise.all(urls.map((path, i) => ({ path, kind: kinds[i % 3], locale: path.split("/").filter(Boolean)[0]?.match(/^(it|de|fr|es|es-419|pt-br|pt-pt|nl|pl)$/)?.[0] ?? "en" })).filter(({ kind, locale }) => kind === which && (!only.length || only.includes(locale))).map(async ({ path, locale }) => {
  const page = await browser.newPage({ viewport: { width, height }, reducedMotion: "reduce", hasTouch: width < 800 });
  await page.goto(at + path);
  await page.evaluate(async () => { await document.fonts.ready; for (const image of document.images) image.loading = "eager"; });
  await page.waitForTimeout(400);
  const wrong = await page.evaluate(() => {
    const wide = document.documentElement.clientWidth;
    const said = [];
    if (document.documentElement.scrollWidth > wide) said.push(`page is ${document.documentElement.scrollWidth} wide`);
    for (const el of document.querySelectorAll("h1,h2,h3,p,a,button,span,li,summary,small,label,td,th,dt,dd")) {
      if (!el.textContent.trim() || !el.checkVisibility({ opacityProperty: true, visibilityProperty: true }) || el.closest(".unseen,[aria-hidden=true],.skip")) continue;
      const range = document.createRange(); range.selectNodeContents(el);
      const box = range.getBoundingClientRect();
      if (box.width && (box.right > wide + 1 || box.left < -1)) said.push(`outside: <${el.tagName.toLowerCase()}> ${el.textContent.trim().slice(0, 50)} (${Math.round(box.left)}..${Math.round(box.right)})`);
      else if (el.scrollWidth > el.clientWidth + 2 && getComputedStyle(el).display !== "inline" && getComputedStyle(el).overflowX !== "visible") said.push(`cut: <${el.tagName.toLowerCase()}> ${el.textContent.trim().slice(0, 50)}`);
    }
    return [...new Set(said)];
  });
  console.log(`${locale} ${path}: ${wrong.length ? `\n   ${wrong.join("\n   ")}` : "fits"}`);
  await page.screenshot({ path: `${out}/${which}-${locale}-${width}.png`, fullPage: true });
  await page.close();
}));
await browser.close();
