// Pictures of Orither's real window with the showcase data, for the pages and the film:
//
//     pnpm --dir desktop dev          (in another terminal)
//     node website/tools/capture.mjs [name…]
//
// Each shot is a page of the window at two pixels to one, or one part of it cut out.

import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright-core";

const HERE = import.meta.dirname;
const OUT = process.env.OUT ?? join(HERE, "../../.claude/launch/captures/desktop");
const AT = process.env.AT ?? "http://localhost:5173";
const NIGHT = new Date("2026-12-27T23:48:20");
const SIZE = { width: 1280, height: 800 };
mkdirSync(OUT, { recursive: true });

const nav = (page, name) => page.locator(".sidebar, nav").getByText(name, { exact: true }).first().click();
const settle = (page, ms = 900) => page.waitForTimeout(ms);

const shots = {
  home: { do: async () => {} },
  whatsapp: { do: async (page) => { await nav(page, "WhatsApp"); await settle(page, 500); await page.getByText("Heron Watch").first().click(); } },
  messages: { do: async (page) => { await nav(page, "Messages"); await settle(page, 400); await page.getByText("Grace Hopper").first().click(); } },
  photos: { do: async (page) => { await nav(page, "Photos"); } },
  files: { do: async (page) => { await nav(page, "Files"); } },
  calls: { do: async (page) => { await nav(page, "Calls"); } },
  clipboard: { do: async (page) => { await nav(page, "Clipboard"); } },
  apps: { do: async (page) => { await nav(page, "Apps"); } },
  search: { do: async (page) => { await page.keyboard.press("Control+k"); await settle(page, 300); await page.keyboard.type("rai", { delay: 60 }); } },
  ringing: { do: async (page) => { await page.evaluate(() => window.callRings("poco")); } },
  talking: { do: async (page) => { await page.evaluate(() => window.callRings("poco")); await settle(page, 700); await page.getByRole("button", { name: /answer/i }).first().click(); } },
  code: { do: async (page) => { await page.evaluate(() => window.smsArrives()); } },
  settings: { do: async (page) => { await nav(page, "Settings"); } },
  link: { query: "pair&cable=ready", do: async () => {} },
};

const wanted = process.argv.slice(2);
const browser = await chromium.launch({ executablePath: "/usr/bin/chromium" });
for (const [name, shot] of Object.entries(shots)) {
  if (wanted.length && !wanted.includes(name)) continue;
  const page = await browser.newPage({ viewport: SIZE, deviceScaleFactor: 2, colorScheme: "dark", locale: "en-GB" });
  // The night of the website: its phone buzzes at 23:47.
  await page.clock.setFixedTime(NIGHT);
  page.on("pageerror", (error) => console.log(name, "page error", error.message));
  await page.goto(`${AT}/?show&dark&wa=native&${shot.query ?? ""}`);
  await settle(page, 2200);
  try {
    await shot.do(page);
  } catch (error) {
    console.log(name, error.message.split("\n")[0]);
  }
  await settle(page, 1100);
  await page.screenshot({ path: join(OUT, `${name}.png`) });
  await page.close();
}
await browser.close();
