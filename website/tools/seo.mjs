// Reads the built site as a search engine does and says what is wrong with it.
//   SITE=https://example.org pnpm exec astro build && node tools/seo.mjs [dist]
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
const dist = process.argv[2] ?? "dist";
const wrong = [];
const files = readdirSync(dist, { recursive: true }).map(String).filter((f) => f.endsWith(".html") && !f.startsWith("film-stage"));
const pages = new Map();
// The path it is served below, as the first page says itself. What is not below it is not on the site.
const base = new URL(readFileSync(join(dist, "index.html"), "utf8").match(/<link rel="canonical" href="([^"]*)"/)[1]).pathname;
const inside = (path) => (path.startsWith(base) ? join(dist, decodeURI(path.slice(base.length))) : join(dist, "outside", path));
const all = (html, re) => [...html.matchAll(re)].map((m) => m.slice(1).map((s) => s?.replaceAll("&#39;", "'").replaceAll("&quot;", '"').replaceAll("&amp;", "&")));
for (const file of files) {
  const html = readFileSync(join(dist, file), "utf8");
  const say = (what) => wrong.push(`${file}: ${what}`);
  const [title] = all(html, /<title>([^<]*)</g)[0] ?? [""];
  const [description] = all(html, /<meta name="description" content="([^"]*)"/g)[0] ?? [""];
  const [canonical] = all(html, /<link rel="canonical" href="([^"]*)"/g)[0] ?? [""];
  const [lang] = all(html, /<html lang="([^"]*)"/g)[0] ?? [""];
  const hreflang = all(html, /<link rel="alternate" hreflang="([^"]*)" href="([^"]*)"/g);
  const lost = file === "404.html";
  if (title.length < 15 || title.length > 62) if (!lost) say(`title is ${title.length} long: ${title}`);
  if (!lost && (description.length < 70 || description.length > 160)) say(`description is ${description.length} long`);
  if (all(html, /<(h1)[\s>]/g).length !== 1) say(`${all(html, /<(h1)[\s>]/g).length} h1`);
  let level = 0;
  for (const [, n] of html.matchAll(/<h([1-6])[\s>]/g)) { if (Number(n) > level + 1) say(`h${level} is followed by h${n}`); level = Number(n); }
  for (const [img] of all(html, /<img ([^>]*)>/g)) if (!/\balt[=\s>]|\balt$/.test(img)) say(`picture without alt: ${img.slice(0, 80)}`);
  if (/[\u2013\u2014]/.test(html.replace(/<(script|style)[\s\S]*?<\/\1>/g, ""))) say("a dash in the words");
  for (const [json] of all(html, /<script type="application\/ld\+json">([\s\S]*?)<\/script>/g)) {
    try { const graph = JSON.parse(readFileSync(join(dist, file), "utf8").match(/<script type="application\/ld\+json">([\s\S]*?)<\/script>/)[1])["@graph"]; pages.set(file, { ...pages.get(file), types: graph.map((g) => g["@type"]) }); for (const video of graph.filter((g) => g["@type"] === "VideoObject")) for (const key of ["contentUrl", "thumbnailUrl", "caption"]) if (!existsSync(inside(new URL(video[key]).pathname))) say(`${key} is not there: ${video[key]}`); } catch (error) { say(`JSON-LD: ${error.message} ${json.slice(0, 40)}`); }
  }
  for (const [picture] of all(html, /<meta property="og:image" content="([^"]*)"/g)) { const at = inside(new URL(picture).pathname); if (!existsSync(at)) say(`no picture ${picture}`); else if (statSync(at).size > 300e3) say(`preview picture is ${statSync(at).size} bytes`); }
  // Links inside the site lead somewhere, and their anchors too.
  for (const [href] of all(html, /<a [^>]*href="(\/[^"]*|#[^"]*)"/g)) {
    const [path, hash] = href.split("#");
    const target = path ? [inside(path), join(inside(path), "index.html")].find((p) => existsSync(p) && statSync(p).isFile()) : join(dist, file);
    if (!target) say(`leads nowhere: ${href}`);
    else if (path && target.endsWith("index.html") && !path.endsWith("/")) say(`leads there by a detour, for want of a slash: ${href}`);
    else if (hash && !readFileSync(target, "utf8").includes(`id="${hash}"`)) say(`no such place: ${href}`);
  }
  pages.set(file, { ...pages.get(file), title, description, canonical, lang, hreflang });
}
const byUrl = new Map([...pages.values()].map((p) => [p.canonical, p]));
for (const [file, { canonical, hreflang, title, description }] of pages) {
  if (file === "404.html") continue;
  if (!canonical.endsWith("/")) wrong.push(`${file}: its address has no slash at its end, so the host sends it on: ${canonical}`);
  if (!hreflang.some(([, href]) => href === canonical)) wrong.push(`${file}: does not name itself among its languages`);
  if (!hreflang.some(([code]) => code === "x-default")) wrong.push(`${file}: no x-default`);
  if (new Set(hreflang.map(([code]) => code)).size !== hreflang.length) wrong.push(`${file}: a country is named twice`);
  for (const [code, href] of hreflang) { const other = byUrl.get(href); if (!other) wrong.push(`${file}: ${code} leads to ${href}, which is not a page`); else if (JSON.stringify(other.hreflang) !== JSON.stringify(hreflang)) wrong.push(`${file}: ${href} does not answer with the same languages`); }
  for (const [other, page] of pages) if (other !== file && other !== "404.html" && (page.title === title || page.description === description)) wrong.push(`${file}: same title or description as ${other}`);
}
const map = readFileSync(join(dist, "sitemap.xml"), "utf8");
for (const [url] of all(map, /<loc>([^<]*)<\/loc>/g)) if (!byUrl.has(url)) wrong.push(`sitemap: ${url} is not a page`);
for (const [url] of byUrl) if (url && !map.includes(`<loc>${url}</loc>`)) wrong.push(`sitemap: ${url} is missing`);
for (const [file, { title, description, types, lang }] of pages) if (!file.includes("/") || /index/.test(file)) console.log(`${lang.padEnd(6)} ${String(title.length).padStart(2)}/${String(description?.length).padStart(3)} ${title} [${types ?? ""}]`);
console.log(`${pages.size} pages, ${wrong.length} faults`);
console.log(wrong.join("\n"));
process.exitCode = wrong.length ? 1 : 0;
