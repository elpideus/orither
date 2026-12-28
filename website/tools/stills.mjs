// Takes the desk's own pictures: the ones that stand for it where nothing moves, the same without the phone for the
// page that is not there, and the preview of every language.
//   node tools/stills.mjs [--at http://localhost:4321] [en it ...]
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, readdirSync, renameSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright-core";

const args = process.argv.slice(2);
const at = args.includes("--at") ? args.splice(args.indexOf("--at"), 2)[1] : "http://localhost:4321";
const all = readdirSync("src/i18n").map((file) => file.replace(".ts", "")).filter((name) => !["index", "words"].includes(name));
const locales = args.length ? args : all;
const out = join(tmpdir(), `orither-stills-${process.pid}`);
mkdirSync(out);
mkdirSync("public/og", { recursive: true });
const browser = await chromium.launch({ executablePath: "/usr/bin/chromium", args: ["--use-angle=gl", "--enable-gpu", "--ignore-gpu-blocklist"] });

async function take(path, name, width, height, scale, css, gone = false) {
  const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: scale });
  await page.addInitScript(() => sessionStorage.setItem("played", "1"));
  await page.goto(at + path);
  await page.addStyleTag({ content: `.nav, .hud, .cue, .skip { visibility: hidden !important; } ${css}` });
  await page.waitForSelector("html[data-desk]");
  if (gone) await page.evaluate(() => { window.desk.phone.visible = false; });
  // The second buzz of the message, when the light is all out.
  await page.waitForFunction(() => Number(document.querySelector("[data-stage]").style.getPropertyValue("--light")) > 0.97);
  await page.waitForTimeout(700);
  await page.screenshot({ path: join(out, name) });
  if (!(await page.locator("html[data-desk]").count())) throw new Error(`${path} went away while its picture was taken`);
  await page.close();
}

// The dev server reads a picture as soon as it changes, so it has to be whole by then. And it reloads the pages, so all are taken first.
const ready = [];
const webp = (name, to, quality) => {
  const made = join(out, to.split("/").pop());
  execFileSync("magick", [join(out, name), "-quality", String(quality), made]);
  ready.push(() => { copyFileSync(made, `${to}.new`); renameSync(`${to}.new`, to); });
};
if (!args.length) {
  const alone = ".first { visibility: hidden !important; }";
  await take("/", "wide.png", 1600, 900, 1.2, alone);
  await take("/", "tall.png", 480, 900, 2, alone);
  await take("/", "wide-gone.png", 1600, 900, 1.2, alone, true);
  await take("/", "tall-gone.png", 480, 900, 2, alone, true);
  webp("wide-gone.png", "src/assets/desk/wide-gone.webp", 80);
  webp("tall-gone.png", "src/assets/desk/tall-gone.webp", 78);
  webp("wide.png", "src/assets/desk/wide.webp", 80);
  webp("tall.png", "src/assets/desk/tall.webp", 78);
}
for (const locale of locales) {
  await take(`/${locale === "en" ? "" : locale}`, `${locale}.png`, 1200, 630, 1, ".first { font-size: 118px !important; top: 74px !important; } .stage::after { content: ''; position: absolute; left: 58px; bottom: 52px; width: 158px; height: 48px; background: url(/brand/wordmark-on-dark.svg) left bottom / contain no-repeat; }");
  webp(`${locale}.png`, `public/og/${locale}.jpg`, 86);
}
await browser.close();
for (const put of ready) put();
rmSync(out, { recursive: true });
console.log("done:", locales.join(" "));
