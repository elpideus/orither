// The photos and files of the pretend phones. What is done with the files stays until the page is loaded again.

import { emit } from "@tauri-apps/api/event";

import clip from "./clip.webm?url";
import { picture, silence } from "./made";
import { photo, PHOTOS, show, shows, sizeOfPhoto } from "./showcase";
import { manyFiles } from "./states";

const minutes = (count: number) => Date.now() - count * 60_000;
const ROOT = "/storage/emulated/0";

interface Thing {
  name: string;
  path: string;
  folder: boolean;
  size: number;
  modified: number;
  mime: string | null;
}

const folder = (path: string, age: number): Thing => ({ name: path.split("/").at(-1)!, path: `${ROOT}/${path}`, folder: true, size: 0, modified: minutes(age), mime: null });
const file = (path: string, mime: string | null, size: number, age: number): Thing => ({ ...folder(path, age), folder: false, size, mime });

let things: Thing[] = [
  folder("DCIM", 30),
  folder("DCIM/Camera", 30),
  folder("Download", 300),
  folder("Music", 9000),
  folder("Pictures", 900),
  folder("Pictures/Empty", 900),
  file("Contratto affitto.pdf", "application/pdf", 2_400_000, 4000),
  file("Matera.mp4", "video/mp4", 840_000_000, 9000),
  file("Matera in HEVC.mov", "video/quicktime", 1_240_000_000, 9100),
  file("Nota vocale.m4a", "audio/mp4", 420_000, 9200),
  file("Spesa.txt", "text/plain", 180, 9300),
  file("Trulli.heic", "image/heic", 3_100_000, 9400),
  file("orither.apk", "application/vnd.android.package-archive", 48_000_000, 9500),
  file("Cancellata.jpg", "image/jpeg", 3_100_000, 9600),
  ...Array.from({ length: 40 }, (_, index) => file(`DCIM/Camera/IMG_${2000 + index}.jpg`, "image/jpeg", 3_000_000 + index * 9_000, 30 + index * 200)),
  ...Array.from({ length: 12 }, (_, index) => file(`Music/Track ${index + 1}.mp3`, "audio/mpeg", 8_000_000, 9000 + index)),
];

const params = new URLSearchParams(location.search);
if (params.has("many")) things = manyFiles;
if (params.has("empty")) things = [];
if (shows) things = [...["DCIM", "DCIM/Camera", "Documents", "Download", "Music", "Pictures"].map((path) => folder(path, 900)), ...show.files.map(([name, mime, size, age]) => file(name, mime, size, age))];

const inside = (path: string, folder: string) => path.startsWith(`${folder}/`);
const isIn = (path: string, folder: string) => inside(path, folder) && !path.slice(folder.length + 1).includes("/");
const GONE = (path: string) => `${path.split("/").at(-1)} is not on your phone any more`;

/** Gives a name a number until nothing has it. */
function free(folder: string, name: string) {
  const [, stem, ending] = /^(.+?)(\.[^.]*)?$/.exec(name)!;
  for (let at = 0; ; at++) {
    const path = `${folder}/${at === 0 ? name : `${stem} (${at})${ending ?? ""}`}`;
    if (!things.some((thing) => thing.path === path)) return path;
  }
}

/** What a phone answers about its files. ?old: one from before they could be moved. */
export function files(method: string, body: Record<string, unknown>) {
  const path = body.path as string;
  const thing = things.find((thing) => thing.path === path);
  if (params.has("old") && ["about", "move", "make"].includes(method)) throw `files has no method "${method}"`;
  switch (method) {
    case "list":
      return things.filter((thing) => isIn(thing.path, path));
    case "about":
      if (!thing || thing.name === "Cancellata.jpg") throw GONE(path);
      return { size: path.endsWith(".pdf") ? pdf().length : thing.size, modified: thing.modified };
    case "delete":
      if (things.some((other) => inside(other.path, path))) throw "This folder still has files in it";
      things = things.filter((thing) => thing.path !== path);
      return null;
    case "make": {
      const made = `${body.folder as string}/${body.name as string}`;
      if (!things.some((thing) => thing.path === made)) things = [...things, folder(made.slice(ROOT.length + 1), 0)];
      return made;
    }
    case "move": {
      if (!thing) throw GONE(path);
      const to = body.folder as string;
      const name = (body.name as string | undefined) ?? thing.name;
      if (to === path || inside(to, path)) throw "A folder cannot go into itself";
      if (`${to}/${name}` === path) return path;
      const place = free(to, name);
      things = things.map((other) => (other === thing ? { ...other, path: place, name: place.split("/").at(-1)! } : inside(other.path, path) ? { ...other, path: place + other.path.slice(path.length) } : other));
      return place;
    }
    default:
      return undefined;
  }
}

/** Files that the person sends arrive at once. */
export function arrive(paths: string[], folder: string) {
  const names = paths.map((path) => free(folder, path.split("/").at(-1)!));
  things = [...things, ...names.map((path) => ({ name: path.split("/").at(-1)!, path, folder: false, size: 2_000_000, modified: Date.now(), mime: path.endsWith(".jpg") ? "image/jpeg" : null }))];
  return names.map((path) => path.split("/").at(-1)!);
}

const SPEED = Number(params.get("speed") ?? 40) * 1e6;
let fetching = 0;

/** Files on their way to be dragged out. ?speed=2: so many megabytes in a second. */
export async function dragged(method: string, wanted: { size: number | null }[] = []) {
  if (method === "stop") return fetching > 0 && fetching++ > 0;
  if (method === "out") return new Promise((done) => setTimeout(done, 400, true));
  const mine = ++fetching;
  for (const [index, { size }] of wanted.entries()) {
    for (let done = 0; done < (size ?? 3e6); done += SPEED / 10) {
      await new Promise((then) => setTimeout(then, 100));
      if (mine !== fetching) throw "Cancelled";
      void emit("notice", { feature: "drag", method: "progress", body: { index, done, total: size, count: wanted.length }, peer: null });
    }
  }
  return wanted.length;
}

const TOTAL = params.has("many") ? 9_000 : shows ? PHOTOS : 300;
const SHAPES = [[4000, 3000], [3000, 4000], [4000, 2250], [1080, 2400], [3000, 3000], [4000, 3000], [12000, 2400]];
const isVideo = (id: number) => !shows && id % 11 === 3;
const shapeOf = (id: number) => (shows ? sizeOfPhoto(id) : SHAPES[id % SHAPES.length]);
/** One the computer cannot read itself, and one nobody can. */
const isHeic = (id: number) => !shows && id % 11 === 5;
const isBroken = (id: number) => !shows && id === 8;

const deleted = new Set<number>();

/** ?asks: the phone asks first, and is told yes after a few seconds. */
export function deletePhotos(ids: string[], gone: () => void) {
  const remove = () => {
    ids.forEach((id) => deleted.add(Number(id)));
    gone();
  };
  if (!params.has("asks")) return remove(), { asks: null };
  setTimeout(remove, 4_000);
  return { asks: "screen" };
}

export function gallery(offset: number, limit: number) {
  const there = Array.from({ length: TOTAL }, (_, id) => id).filter((id) => !deleted.has(id));
  return there.slice(offset, offset + limit).map((id) => {
    const [width, height] = shapeOf(id);
    const video = isVideo(id);
    return { id: String(id), name: `IMG_${id}.${video ? "mp4" : isHeic(id) ? "heic" : "jpg"}`, date: minutes(id * (params.has("many") ? 60 : 400)), video, width, height, size: video ? 90_000_000 : 3_400_000, mime: video ? "video/mp4" : isHeic(id) ? "image/heic" : "image/jpeg", lasts: video ? 20_000 : null };
  });
}

const NOTHING = "data:image/heic;base64,AAAA";

/** Where the picture of something is, small or whole. */
export function pictureOf(feature: string, method: string, body: Record<string, unknown>) {
  if (feature === "gallery") {
    const id = Number(body.id);
    const [width, height] = shapeOf(id);
    if (method !== "thumbnail" && (isBroken(id) || (method === "original" && isHeic(id)))) return NOTHING;
    if (shows) return photo(id);
    const scale = method === "thumbnail" ? 360 / Math.max(width, height) : 1;
    return picture(`photo ${id}`, Math.round(width * scale), Math.round(height * scale));
  }
  const path = String(body.path);
  if (method === "read") {
    if (path.endsWith(".pdf")) return bytesOf(pdf(), body, "application/pdf");
    if (path.endsWith(".txt")) return bytesOf("Pane\nLatte\nCaffè\nBasilico\n\nPerò non troppo pane.\n", body, "text/plain");
    if (path.endsWith(".heic") || path.endsWith("Cancellata.jpg")) return NOTHING;
  }
  if (!/\.(jpg|heic|mp4|mov)$/.test(path)) return NOTHING;
  const [width, height] = /\.(mp4|mov)$/.test(path) ? [4000, 2250] : shapeOf(path.length + Number(/(\d)\./.exec(path)?.[1] ?? 0));
  const scale = method === "thumbnail" ? 256 / Math.max(width, height) : 1;
  return picture(path, Math.round(width * scale), Math.round(height * scale));
}

function bytesOf(text: string, { from = 0, count = Infinity }: { from?: number; count?: number }, mime: string) {
  const bytes = new TextEncoder().encode(text);
  return URL.createObjectURL(new Blob([bytes.slice(from, from + count)], { type: mime }));
}

/** Where a sound or a video plays from. */
export function play(body: { feature: string; mime?: string; body: { id?: string; path?: string } }) {
  if (params.has("old")) throw "Orither on this phone is too old to send parts of a file";
  const path = body.body.path ?? "";
  if (path.endsWith(".mov")) return { address: "data:video/mp4;base64,AAAA", size: 46_375, systems: true };
  return { address: body.mime?.startsWith("audio/") ? silence(12) : clip, size: 46_375, systems: true };
}

/** A contract of three pages, as small as a document can be. */
function pdf(): string {
  const page = (number: number) => {
    const words = `BT /F1 26 Tf 72 740 Td (Contratto di locazione) Tj 0 -40 Td /F1 12 Tf (Pagina ${number} di 3) Tj ${Array.from({ length: 30 }, (_, line) => `0 -18 Td (Articolo ${number}.${line + 1}: le parti convengono quanto segue.) Tj`).join(" ")} ET`;
    return `<< /Length ${words.length} >>\nstream\n${words}\nendstream`;
  };
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 >>",
    ...[6, 7, 8].map((content) => `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents ${content} 0 R /Resources << /Font << /F1 9 0 R >> >> >>`),
    ...[1, 2, 3].map(page),
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
  ];
  let text = "%PDF-1.4\n";
  const places = objects.map((object, index) => {
    const at = text.length;
    text += `${index + 1} 0 obj\n${object}\nendobj\n`;
    return at;
  });
  const start = text.length;
  text += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n${places.map((at) => `${String(at).padStart(10, "0")} 00000 n \n`).join("")}trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${start}\n%%EOF\n`;
  return text;
}
