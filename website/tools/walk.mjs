// Goes through the opening as hands do, and says at which line each gesture ends.
//   node tools/walk.mjs <out folder> [mouse|flick|pad|swipe|keys] [address]
import { mkdirSync } from "node:fs";
import { chromium } from "playwright-core";
const [out, how = "mouse", at = "http://localhost:4321/"] = process.argv.slice(2);
mkdirSync(out, { recursive: true });
const phone = how === "swipe";
const browser = await chromium.launch({ executablePath: "/usr/bin/chromium", args: ["--use-angle=gl", "--enable-gpu", "--ignore-gpu-blocklist", "--mute-audio"] });
const context = await browser.newContext({ viewport: phone ? { width: 390, height: 844 } : { width: 1440, height: 810 }, hasTouch: phone, isMobile: phone });
const page = await context.newPage();
page.on("pageerror", (e) => console.log("page error:", e.message));
await page.addInitScript(() => sessionStorage.setItem("played", "1"));
await page.goto(at);
await page.waitForSelector("html[data-desk]");
await page.waitForTimeout(700);
const cdp = await context.newCDPSession(page);
const wait = (ms) => page.waitForTimeout(ms);
const where = () => page.evaluate(() => {
  const all = document.querySelector("[data-story]").offsetHeight - innerHeight;
  const seen = [...document.querySelectorAll("[data-line], [data-says]")].filter((one) => getComputedStyle(one).visibility === "visible" && Number(getComputedStyle(one).opacity) > 0.5).map((one) => one.dataset.line ?? "THE COMPUTER");
  return `${(scrollY / all).toFixed(3)} ${seen.join("+") || "-"}`;
});
const swipe = async (up) => {
  const y = up ? 620 : 260;
  await cdp.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: 195, y }] });
  for (let i = 1; i <= 10; i++) { await cdp.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: [{ x: 195, y: y + (up ? -1 : 1) * i * 24 }] }); await wait(14); }
  await cdp.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
};
const hand = {
  mouse: (down) => page.mouse.wheel(0, down ? 100 : -100),
  flick: async (down) => { for (let i = 0; i < 5; i++) { await page.mouse.wheel(0, down ? 100 : -100); await wait(45); } },
  pad: async (down) => { for (let i = 0; i < 70; i++) { const size = i < 6 ? 12 + i * 14 : Math.max(1, Math.round(82 * 0.93 ** (i - 6))); await page.mouse.wheel(0, down ? size : -size); await wait(12); } },
  swipe, keys: (down) => page.keyboard.press(down ? "ArrowDown" : "ArrowUp"),
}[how];
console.log(`${how} start: ${await where()}`);
for (let i = 1; i <= 5; i++) { await hand(true); await wait(1700); console.log(`${how} down ${i}: ${await where()}`); if (i === 5) await page.screenshot({ path: `${out}/${how}-let.png` }); }
let turns = 0;
while (turns < 40 && !(await where()).includes("COMPUTER")) { await hand(true); turns++; await wait(phone ? 900 : 260); if (turns === 3) await page.screenshot({ path: `${out}/${how}-crossing.png` }); }
await wait(700);
console.log(`${how} the computer after ${turns} more: ${await where()}`);
await page.screenshot({ path: `${out}/${how}-computer.png` });
let back = 0;
while (back < 40 && Number((await where()).split(" ")[0]) > 0.452) { await hand(false); back++; await wait(phone ? 1100 : 400); }
await wait(1500);
console.log(`${how} back after ${back}: ${await where()}`);
for (let i = 1; i <= 2; i++) { await hand(false); await wait(1700); console.log(`${how} up ${i}: ${await where()}`); }
await browser.close();
