// Draws the film. To draw all of it, build it first, for the dev server reloads its page whenever a file is saved:
//   FILM=1 pnpm exec astro build --outDir .film, serve .film, and give its address as AT=http://...
//   node tools/film.mjs look <out folder> 4.2,8,12.5      frames at those seconds
//   node tools/film.mjs frames <out file.mkv> <part> <parts>   one part of all its frames, 60 a second
//   node tools/film.mjs sounds <out file.json>             what is heard and read, and when
//   node tools/film.mjs mix <that file> <out file.wav>     puts the recordings where they are heard
import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { chromium } from "playwright-core";

const FPS = 60;
const [what, out, a, b] = process.argv.slice(2);

if (what === "mix") {
  // Whose they are is in SOUNDS.md. These are how loud each one is beside the others.
  const LOUD = { "buzz-1": 0.8, "buzz-2": 0.8, "buzz-3": 0.8, "buzz-4": 0.8, down: 0.8, up: 0.5, lamp: 0.6, light: 0.4, land: 0.12, copy: 0.25, air: 0.3, room: 0.32, music: 0.62 };
  const { length, sounds } = JSON.parse(readFileSync(out, "utf8"));
  const file = (name) => (name === "music" ? "film/sounds/music.mp3" : name === "air" ? "film/sounds/air.mp3" : `src/assets/sounds/${name}.mp3`);
  const music = sounds.find(({ name }) => name === "music").at;
  const end = length - 5.2;
  const inputs = [], chains = [];
  for (const { name, at, gain } of sounds) {
    inputs.push(...(name === "room" ? ["-stream_loop", "-1", "-t", String(length)] : []), "-i", file(name));
    // At night there is the room; in the light there is music, which stops as the light goes.
    const own = name === "room" ? `volume='if(lt(t,${music}),1,if(lt(t,${end}),0,1))':eval=frame,afade=t=in:d=1.2,afade=t=out:st=${length - 0.9}:d=0.15` : name === "music" ? `atrim=0:${end - music},afade=t=out:st=${end - music - 1.6}:d=1.6` : "anull";
    chains.push(`[${chains.length}:a]aformat=sample_rates=48000:channel_layouts=stereo,${own},volume=${(LOUD[name] * gain).toFixed(3)},adelay=${Math.round(at * 1000)}:all=1[s${chains.length}]`);
  }
  const graph = `${chains.join(";")};${chains.map((_, i) => `[s${i}]`).join("")}amix=inputs=${chains.length}:normalize=0:duration=longest,apad,atrim=0:${length},volume=5.5dB,alimiter=limit=0.82:level=0:attack=2:release=60[out]`;
  execFileSync("ffmpeg", ["-v", "error", "-y", ...inputs, "-filter_complex", graph, "-map", "[out]", a], { stdio: "inherit" });
  process.exit();
}
const browser = await chromium.launch({ executablePath: "/usr/bin/chromium", args: ["--use-angle=gl", "--enable-gpu", "--ignore-gpu-blocklist"] });
const page = await browser.newPage({ viewport: { width: 1920, height: 1080 } });
page.on("console", (m) => ["error", "warning"].includes(m.type()) && console.log(m.text().slice(0, 400)));
page.on("pageerror", (e) => console.log("page error:", e.message, e.stack?.slice(0, 400)));
await page.goto(`${process.env.AT ?? "http://localhost:4321"}/film-stage/?still`);
await page.waitForFunction(() => window.film);
await page.evaluate(() => window.film.ready);
const length = await page.evaluate(() => window.film.length);
const cdp = await page.context().newCDPSession(page);
const frame = async (time, format, quality) => {
  await page.evaluate((t) => { window.film.draw(t); return new Promise((done) => requestAnimationFrame(() => done())); }, time);
  return Buffer.from((await cdp.send("Page.captureScreenshot", { format, quality, optimizeForSpeed: true })).data, "base64");
};
if (what === "look") {
  mkdirSync(out, { recursive: true });
  console.log("length", length.toFixed(3));
  for (const time of a.split(",").map(Number)) writeFileSync(`${out}/${time.toFixed(2).padStart(5, "0")}.png`, await frame(time, "png"));
} else if (what === "sounds") writeFileSync(out, JSON.stringify(await page.evaluate(() => ({ length: window.film.length, sounds: window.film.sounds, captions: window.film.captions })), null, 1));
else {
  const total = Math.round(length * FPS);
  const [part, parts] = [Number(a), Number(b)];
  const [from, to] = [Math.floor((total * part) / parts), Math.floor((total * (part + 1)) / parts)];
  const ffmpeg = spawn("ffmpeg", ["-v", "error", "-y", "-f", "image2pipe", "-c:v", "mjpeg", "-r", String(FPS), "-i", "-", "-c:v", "libx264", "-preset", "veryfast", "-crf", "8", "-pix_fmt", "yuv444p", out], { stdio: ["pipe", "inherit", "inherit"] });
  for (let i = from; i < to; i++) if (!ffmpeg.stdin.write(await frame(i / FPS, "jpeg", 97))) await new Promise((go) => ffmpeg.stdin.once("drain", go));
  ffmpeg.stdin.end();
  await new Promise((done) => ffmpeg.on("close", done));
  console.log("part", part, "done:", to - from, "frames");
}
await browser.close();
