// Orither's own WhatsApp client in a plain browser, as its helper's stand-in has it: ?wa=native is
// linked, ?wa=many has 500 chats and 2,000 messages in the first, ?wa=link waits on a QR code,
// ?wa=code on a code to type, ?wa=web has WhatsApp Web chosen instead; without it, the client's first
// page, as a new person has it. waArrives(), waTyping(), waLinks(), waDrops() and waState() act things
// out from the console.

import { emit } from "@tauri-apps/api/event";

import type { Media, Message, NativeChat } from "../features/whatsapp/client";
import { picture, silence } from "./made";
import { show, shows } from "./showcase";

const wanted = new URLSearchParams(location.search).get("wa");
const many = wanted === "many";
const linked = wanted === "native" || many;
const web = wanted === "web";
const minutes = (count: number) => Math.floor(Date.now() / 1000 - count * 60) * 1000;

const ADA = "15550009@s.whatsapp.net";
const CHARLES = "15550002@s.whatsapp.net";
const MARY = "15550003@s.whatsapp.net";
const GROUP = "120363000000000001@g.us";
const FAMILY = "120363000000000002@g.us";
type Someone = [id: string, name: string];
const charles: Someone = ["222@lid", "Charles"];
const mary: Someone = ["999@lid", "Mary"];
const grace: Someone = ["333@lid", "Grace Hopper"];
const mum: Someone = ["444@lid", "Mum"];

const said = (id: string, from: Someone | null, text: string, at: number, more: Partial<Message> = {}): Message => ({
  id,
  from: from ? from[1] : "You",
  from_id: from ? from[0] : ADA,
  mine: !from,
  text,
  at,
  media: null,
  album: null,
  link: null,
  mentions: [],
  quote: null,
  reactions: [],
  votes: [],
  state: from ? null : "read",
  error: null,
  elsewhere: null,
  waiting: false,
  forwarded: false,
  edited: false,
  deleted: false,
  ...more,
});

/** A tiny soft picture, as comes with a photo before the photo. */
function thumb(seed: number): string {
  const canvas = document.createElement("canvas");
  [canvas.width, canvas.height] = [24, 18];
  const paint = canvas.getContext("2d")!;
  const fill = paint.createLinearGradient(0, 0, 24, 18);
  fill.addColorStop(0, `hsl(${(seed * 47) % 360} 55% 55%)`);
  fill.addColorStop(1, `hsl(${(seed * 47 + 50) % 360} 55% 32%)`);
  paint.fillStyle = fill;
  paint.fillRect(0, 0, 24, 18);
  return canvas.toDataURL("image/jpeg", 0.6).split(",")[1];
}
/** A map of a place that is nowhere: a pool in a marsh, a lane along it, and the car park. */
function map(): string {
  const canvas = Object.assign(document.createElement("canvas"), { width: 640, height: 290 });
  const draw = canvas.getContext("2d")!;
  const fill = (color: string, shape: string) => { draw.fillStyle = color; draw.fill(new Path2D(shape)); };
  const line = (color: string, width: number, shape: string) => Object.assign(draw, { strokeStyle: color, lineWidth: width, lineCap: "round", lineJoin: "round" }).stroke(new Path2D(shape));
  fill("#ebe8e1", "M0 0H640V290H0Z");
  fill("#cfe3c0", "M0 0H398C412 74 372 118 384 176 392 226 350 262 356 290H0Z");
  fill("#bcd8ab", "M0 176C60 160 104 196 150 214 190 230 196 262 188 290H0Z");
  fill("#a5cfe6", "M92 62C140 22 226 24 272 58 318 92 300 142 244 156 196 168 170 146 128 150 72 154 52 98 92 62Z");
  line("#a5cfe6", 13, "M262 142C300 178 286 222 318 256 330 270 330 280 332 300");
  for (const [x, y, wide, high] of [[452, 30, 44, 26], [508, 26, 30, 34], [556, 34, 52, 24], [460, 96, 28, 32], [506, 92, 54, 26], [580, 96, 34, 36], [452, 196, 36, 28], [508, 200, 28, 40], [560, 196, 56, 26], [474, 250, 40, 24]]) fill("#dcd7cc", `M${x} ${y}h${wide}v${high}h${-wide}Z`);
  const roads = ["M432-10C440 70 404 120 416 176 424 224 392 262 396 300", "M408 160C480 148 560 164 650 150", "M428 74H650", "M540 74V300", "M414 236C330 214 250 214 176 236 110 254 60 232-10 246"];
  for (const road of roads) line("#cbc5b8", 13, road);
  for (const road of roads) line("#ffffff", 10, road);
  line("#a78f62", 2.5, "M340 218C330 178 312 172 316 132 320 80 280 34 214 26 150 18 92 32 70 76");
  Object.assign(draw, { fillStyle: "#6f6a60", font: "500 13px system-ui, sans-serif" }).fillText("Marsh Lane", 196, 252);
  Object.assign(draw, { fillStyle: "#3f7d9c", font: "italic 500 15px system-ui, sans-serif" }).fillText("North pool", 148, 100);
  fill("#4d79c7", "M352 176h24a4 4 0 0 1 4 4v24a4 4 0 0 1-4 4h-24a4 4 0 0 1-4-4v-24a4 4 0 0 1 4-4Z");
  Object.assign(draw, { fillStyle: "#ffffff", font: "700 19px system-ui, sans-serif" }).fillText("P", 358, 199);
  fill("#00000033", "M364 173m-9 0a9 4 0 1 0 18 0a9 4 0 1 0-18 0Z");
  fill("#e0443a", "M364 172C350 150 342 140 342 127a22 22 0 1 1 44 0c0 13-8 23-22 45Z");
  fill("#7d1f19", "M364 127m-8 0a8 8 0 1 0 16 0a8 8 0 1 0-16 0Z");
  return canvas.toDataURL("image/jpeg", 0.92).split(",")[1];
}

const photo = (seed: number, width = 1600, height = 1200, more: Partial<Media> = {}): { media: Media } => ({ media: { kind: "image", mime: "image/jpeg", size: 480_000, width, height, thumb: thumb(seed), ...more } });
const waveform = btoa(String.fromCharCode(...Array.from({ length: 64 }, (_, at) => Math.round(30 + 70 * Math.abs(Math.sin(at / 3) * Math.cos(at / 11))))));

const messages: Record<string, Message[]> = {
  [CHARLES]: [
    said("m0", null, "Back from the marsh. The path by the weir is flooded, so take the upper one if you come before Saturday.", minutes(1_600), { reactions: [{ emoji: "👍", mine: false, from: "Charles" }] }),
    said("m1", charles, "Tea at four?", minutes(52)),
    said("m3", null, "Yes! Bring the *good* biscuits", minutes(51), { state: "delivered", edited: true }),
    said("u1", charles, "This is the hide I meant: https://example.org/hides/north-pool.", minutes(48), {
      link: { url: "https://example.org/hides/north-pool", title: "North Pool Hide", description: "A quiet hide over the north pool, open from dawn to dusk all year round.", thumb: thumb(9) },
    }),
    said("m4", null, "😍", minutes(47)),
    said("f0", null, "On my way", minutes(40), { state: "failed", error: "WhatsApp took too long to answer. Try again." }),
    said("m2", charles, "", minutes(3), { media: { kind: "voice", mime: "audio/ogg; codecs=opus", seconds: 14, size: 31_000, waveform }, quote: { id: "m1", from: "Charles", mine: false, text: "Tea at four?", kind: null, thumb: null } }),
    said("m5", charles, "", minutes(2), { media: { kind: "voice", mime: "audio/ogg; codecs=opus", seconds: 4, size: 9_000, waveform } }),
  ],
  [MARY]: [
    said("h1", mary, "Hello from before.", minutes(3_300)),
    said("x1", mary, "", minutes(310), photo(3)),
    said("x2", mary, "The one from this morning", minutes(300), photo(31, 900, 1600)),
    said("x3", mary, "", minutes(295), photo(17)),
    said("h2", mary, "Did the *herons* come back?", minutes(290)),
    said("o1", mary, "", minutes(280), { elsewhere: "View once message" }),
  ],
  [GROUP]: [
    said("g1", mary, "Saturday at seven, by the north pool", minutes(1_530)),
    ...[1, 2, 3, 4, 5, 6].map((at) => said(`al${at}`, charles, at === 1 ? "The nest, all week" : "", minutes(140), { ...photo(at, at % 2 ? 4000 : 3000, at % 2 ? 3000 : 4000), album: "ALBUM1" })),
    said("g3", mary, "", minutes(128), { media: { kind: "sticker", mime: "image/webp", size: 30 } }),
    said("v1", grace, "", minutes(127), { media: { kind: "video", mime: "video/mp4", size: 33_000, seconds: 6, width: 640, height: 360, thumb: thumb(12) } }),
    said("g4", null, "I'll bring the _good_ binoculars", minutes(126), { quote: { id: "g1", from: "Mary", mine: false, text: "Saturday at seven, by the north pool", kind: null, thumb: null } }),
    said("d1", grace, "", minutes(60), { media: { kind: "document", mime: "application/pdf", name: "North pool walk, with the detour.pdf", size: 1_240_000, pages: 3 } }),
    said("p1", mary, "", minutes(50), {
      media: { kind: "poll", question: "Where do we meet?", answers: ["The north pool", "The weir", "The car park"], multiple: false },
      votes: [
        { from: "Mary", mine: false, answers: ["The north pool"] },
        { from: "Charles", mine: false, answers: ["The north pool"] },
        { from: "Grace Hopper", mine: false, answers: ["The weir"] },
      ],
    }),
    said("l1", grace, "", minutes(45), { media: { kind: "location", lat: 52.1, lng: 4.3, name: "North pool car park", address: "Marsh Lane 1", thumb: map() } }),
    said("c1", mary, "", minutes(44), { media: { kind: "contact", name: "Warden", contacts: [{ name: "Marsh Warden", numbers: ["+1 555 0100"] }] } }),
    said("w1", charles, "", minutes(43), { waiting: true }),
    said("k1", null, "Sorry, wrong group", minutes(42), { deleted: true }),
    said("n1", mary, "@555 will you count again? @222 has the sheet", minutes(12), { mentions: [{ user: "555", name: "You", id: ADA }, { user: "222", name: "Charles", id: charles[0] }], reactions: [{ emoji: "😍", mine: false, from: "Charles" }, { emoji: "👍", mine: true, from: "You" }] }),
  ],
  [FAMILY]: [
    said("f1", mum, "", minutes(24), photo(41, 1200, 1600)),
    said("f2", mum, "", minutes(23), photo(42)),
    said("f3", mum, "", minutes(23), photo(43)),
    said("f4", mum, "Sunday lunch at ours?", minutes(19)),
    said("f5", mum, "", minutes(18), { forwarded: true, media: { kind: "gif", mime: "video/mp4", size: 33_000, width: 640, height: 360, thumb: thumb(17) } }),
  ],
  "15550004@g.us": [said("b1", ["15550004@s.whatsapp.net", "Theo"], "Ride moved to Sunday", minutes(1_500))],
  "15550005@s.whatsapp.net": [said("o2", ["15550005@s.whatsapp.net", "Old landlord"], "The deposit is back", minutes(40_000))],
  "15550007@s.whatsapp.net": [said("k2", null, "Thanks, see you Monday", minutes(3_000), { state: "delivered" })],
  "15550008@s.whatsapp.net": [said("d2", ["15550008@s.whatsapp.net", "Dentist Ferri"], "Your appointment is on Thursday at 9:30", minutes(7_000))],
};

if (shows) for (const [id, lines] of Object.entries(messages)) messages[id] = lines.filter((line) => !show.hidden.includes(line.id));

const chat = (id: string, title: string, more: Partial<NativeChat> = {}): NativeChat => ({
  id, ids: [id], title, kind: id.endsWith("@g.us") ? "group" : "direct", unread: 0, marked: false, pinned: false, archived: false, muted: false, at: 0, last: null, draft: "",
  number: id.endsWith("@g.us") ? null : `+${id.split("@")[0]}`, members: 0, ...more,
});
const chats: NativeChat[] = [
  chat(CHARLES, "Charles", { ids: [CHARLES, "222@lid"], unread: 2, pinned: true }),
  chat(FAMILY, "Family", { unread: 5, members: 5 }),
  chat(GROUP, "Heron Watch", { marked: true, members: 4 }),
  chat(MARY, "Mary", { ids: [MARY, "999@lid"], draft: "They did, two of" }),
  chat("15550004@g.us", "Bike club", { muted: true, unread: 4, members: 31 }),
  chat("15550007@s.whatsapp.net", "Kofi Mensah"),
  chat("15550008@s.whatsapp.net", "Dentist Ferri"),
  chat("15550005@s.whatsapp.net", "Old landlord", { archived: true }),
];
if (many) {
  const words = ["Yes", "On the way, give me ten minutes", "Did you see the one by the weir this morning? It stood there for an hour and never moved.", "Ha!", "Tomorrow then", "I'll ask Grace"];
  messages[CHARLES] = Array.from({ length: 2_000 }, (_, at) => said(`many${at}`, at % 3 ? charles : null, at % 17 ? words[at % words.length] : "", minutes((2_000 - at) * 7), at % 17 ? {} : photo(at)));
  for (let at = 0; at < 492; at++) {
    const id = `1666${1000 + at}@s.whatsapp.net`;
    chats.push(chat(id, `Person ${at + 1}`, { unread: at % 9 ? 0 : (at % 5) + 1 }));
    messages[id] = [said(`one${at}`, [id, `Person ${at + 1}`], words[at % words.length], minutes(60 * (at + 2)))];
  }
}

const list = () => {
  for (const one of chats) {
    const last = messages[one.id]?.at(-1);
    if (!last) continue;
    const text = last.mentions.reduce((text, { user, name }) => text.replaceAll(`@${user}`, `@${name}`), last.text);
    one.at = last.at;
    one.last = { id: last.id, text, at: last.at, mine: last.mine, state: last.state, kind: last.media?.kind ?? null, name: last.media?.name ?? null, from: last.from, deleted: last.deleted, elsewhere: last.elsewhere, waiting: last.waiting };
  }
  return { chats: chats.filter(({ at, kind, draft }) => at > 0 || kind === "group" || draft).sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.at - a.at) };
};

const me = { id: ADA, name: "Ada", phone: "+15550009" };
const state: Record<string, unknown> = {
  mode: web ? "web" : "native",
  understood: Boolean(wanted) && !web,
  receipts: true,
  notify: true,
  state: linked ? "online" : wanted && !web ? "linking" : "off",
  step: wanted === "link" ? { kind: "qr", code: "2@stand-in,not-a-real-code,made-up-for-the-preview" } : wanted === "code" ? { kind: "pair_code", code: "HERO-N123" } : null,
  error: null,
  linked,
  me: linked ? me : null,
  missing: false,
};
const unread = () => chats.filter((chat) => !chat.archived && !chat.muted && (chat.unread > 0 || chat.marked)).length;
const status = () => ({ ...state, unread: unread() });
const tell = (method: string, body: object) => void emit("notice", { feature: "whatsapp", method, body, peer: null });
let told = unread();
const tellStatus = () => {
  told = unread();
  tell("client", status());
};
const changed = (id: string, lines: string[] | null = []) => {
  tell("updated", { chats: [{ id, lines }] });
  if (unread() !== told) tellStatus();
};

const PAGE = 60;
/** Files WhatsApp's servers no longer have, in the words of `native/helper.rs` and `native/files.rs`. */
const gone = new Map([
  ["x1", "WhatsApp no longer has it, and neither does your phone."],
  ["x2", "WhatsApp no longer has it. Turn on Files for your phone and try again to get it from there."],
  ["x3", "WhatsApp no longer has it. Connect your phone to Orither and try again to get it from there."],
]);
const files = new Map<string, { address: string; kind: string; name: string }>();
let sent = 0;
let recording: ReturnType<typeof setInterval> | undefined;

/** Where the pretend client's pictures and files are. */
export function whatsappMedia(method: string, body: { id?: string; chat?: string; token?: string }): string {
  if (method === "attached") return files.get(body.token ?? "")?.address ?? "";
  // Some people show no picture to anyone.
  if (method === "picture") return !body.id || /1555000[35]|999@|333@|@g/.test(body.id) ? "" : picture(body.id, 200, 200);
  const message = messages[body.chat ?? ""]?.find(({ id }) => id === body.id);
  const kind = message?.media?.kind;
  if (message?.media?.name && files.has(message.media.name)) return files.get(message.media.name)!.address;
  if (kind === "voice" || kind === "audio") return silence(message?.media?.seconds ?? 4);
  if (kind === "video" || kind === "gif") return new URL("../../src-tauri/src/features/whatsapp/native/stand_in_clip.mp4", import.meta.url).href;
  return picture(`${body.chat}${body.id}`, message?.media?.width ?? 512, message?.media?.height ?? 512);
}

function attached(name: string, address: string) {
  const token = `token${files.size}`;
  const kind = /\.(jpe?g|png|webp)$/i.test(name) ? "image" : /\.mp4$/i.test(name) ? "video" : "document";
  files.set(token, { address, kind, name });
  return { token, name, size: 420_000, kind, mime: "", seconds: null, waveform: null };
}

function goes(chat: string, line: Message) {
  (messages[chat] ??= []).push(line);
  changed(chat, [line.id]);
  (["sent", "delivered", "read"] as const).forEach((reached, step) =>
    setTimeout(() => {
      line.state = reached;
      changed(chat, [line.id]);
    }, 500 + step * 800),
  );
}

/** What the computer would answer the page. */
export function whatsappClient(method: string, body: Record<string, any>): unknown {
  const kept = chats.find(({ id, ids }) => id === body.chat || ids.includes(body.chat));
  const lines = messages[kept?.id ?? ""] ?? [];
  const line = lines.find(({ id }) => id === body.id);
  switch (method) {
    case "client":
      return status();
    case "use":
      if (body.mode === "native") {
        const understood = Boolean(state.understood || body.understood);
        Object.assign(state, { mode: "native", understood, error: null, state: state.linked ? "online" : understood ? "linking" : "off", step: null });
        if (understood && !state.linked) setTimeout(() => (Object.assign(state, { step: { kind: "qr", code: "2@stand-in,not-a-real-code,made-up-for-the-preview" } }), tellStatus()), 500);
      } else Object.assign(state, { mode: "web", state: "off", step: null });
      return status();
    // The browser cannot show WhatsApp Web: while it is chosen, the page is as while it opens.
    case "web":
      return state.mode === "web" ? { state: "opening", unread: 4, error: null } : undefined;
    case "place":
      return null;
    case "link":
      Object.assign(state, { state: "linking", error: null, step: null });
      tellStatus();
      setTimeout(() => {
        state.step = body.phone ? { kind: "pair_code", code: "HERO-N123" } : { kind: "qr", code: "2@stand-in,not-a-real-code,made-up-for-the-preview" };
        tellStatus();
      }, 500);
      return null;
    case "connect":
      whatsapp.waState("online");
      return status();
    case "cancel":
      Object.assign(state, { state: "off", step: null });
      tellStatus();
      return null;
    case "unlink":
      Object.assign(state, { understood: false, state: "off", step: null, linked: false, me: null });
      setTimeout(tellStatus, 300);
      return { confirmed: true };
    case "options":
      Object.assign(state, body);
      tellStatus();
      return status();
    case "list":
      return structuredClone(list());
    case "people":
      return { people: [{ id: CHARLES, title: "Charles", number: "+15550002" }, { id: "15550011@s.whatsapp.net", title: "Beatrix Potter", number: "+15550011" }] };
    case "about": {
      const row = kept ?? chat(body.chat, "Beatrix Potter");
      const people = row.id === GROUP ? [{ id: ADA, name: "You", number: "+15550009", admin: true, me: true }, ...[mary, charles, grace].map(([id, name]) => ({ id, name, number: null, admin: name === "Mary", me: false }))] : [];
      return { ...row, people, about: row.id === GROUP ? "Counting herons since 1998. Meet at https://example.org/marsh" : "", disappears: row.id === MARY ? 604_800 : 0, quiet: row.id === "15550004@g.us" };
    }
    case "info":
      return { about: kept?.kind === "direct" ? "At the marsh" : null };
    case "messages": {
      const place = (id: string) => lines.findIndex((line) => line.id === id);
      const end = body.before ? place(body.before) : lines.length;
      const around = body.around ? place(body.around) : -1;
      const start = Math.max(0, (around >= 0 ? around : end) - PAGE);
      const page = body.ids ? lines.filter(({ id }) => body.ids.includes(id)) : lines.slice(start, end);
      const first = kept?.unread ? lines.filter(({ mine }) => !mine).at(-kept.unread)?.id : null;
      return structuredClone({ chat: body.chat, lines: page, more: start > 0, unread_from: first ?? null });
    }
    case "search": {
      const words = String(body.text).toLowerCase();
      const found = Object.entries(messages).flatMap(([id, lines]) => (body.chat && id !== body.chat ? [] : lines.filter(({ text, media }) => `${text} ${media?.name ?? ""}`.toLowerCase().includes(words)).map((line) => ({ chat: id, title: chats.find((chat) => chat.id === id)?.title, id: line.id, at: line.at, from: line.from, mine: line.mine, text: line.text || line.media?.name, kind: line.media?.kind ?? null }))));
      return { found: found.sort((a, b) => b.at - a.at).slice(0, 200) };
    }
    case "read":
      if (kept) Object.assign(kept, { unread: 0, marked: false });
      changed(body.chat);
      return null;
    case "draft":
      if (kept) kept.draft = body.text;
      changed(body.chat);
      return null;
    case "set_chat":
      if (kept) Object.assign(kept, { pinned: body.pinned ?? kept.pinned, archived: body.archived ?? kept.archived, marked: body.marked ?? kept.marked, muted: body.muted_until === undefined ? kept.muted : body.muted_until !== 0 });
      changed(body.chat);
      return true;
    case "play":
      return { address: whatsappMedia(body.token ? "attached" : "file", body) };
    case "fetch":
      return new Promise((done, failed) => setTimeout(() => (gone.has(body.id) ? failed(gone.get(body.id)) : done(null)), 350));
    case "react":
      if (!line) throw "That message is gone";
      line.reactions = [...line.reactions.filter(({ mine }) => !mine), ...(body.emoji ? [{ emoji: body.emoji, mine: true, from: "You" }] : [])];
      changed(body.chat, [body.id]);
      return null;
    case "vote":
      if (!line) throw "That message is gone";
      line.votes = [...line.votes.filter(({ mine }) => !mine), { from: "You", mine: true, answers: body.answers }];
      changed(body.chat, [body.id]);
      return null;
    case "edit":
      Object.assign(line!, { text: body.text, edited: true });
      changed(body.chat, [body.id]);
      return null;
    case "delete":
      if (body.everyone) Object.assign(line!, { deleted: true, text: "", media: null, reactions: [] });
      else lines.splice(lines.indexOf(line!), 1);
      changed(body.chat, [body.id]);
      return null;
    case "played":
      line!.state = "played";
      changed(body.chat, [body.id]);
      return null;
    case "again":
      line!.error = null;
      line!.state = "sending";
      changed(body.chat, [body.id]);
      setTimeout(() => ((line!.state = "delivered"), changed(body.chat, [body.id])), 700);
      return null;
    case "forward":
      for (const to of body.to as string[]) goes(to, { ...said(`s${++sent}`, null, line!.text, Date.now(), { media: line!.media, forwarded: true, state: "sending" }) });
      return null;
    case "older":
      setTimeout(() => tell("older", { chat: body.chat, came: 0 }), 1_200);
      return null;
    case "attach":
      return { files: body.data ? [attached(body.name, `data:image/jpeg;base64,${body.data}`)] : (body.paths as string[]).map((path) => attached(path.split("/").pop()!, picture(path, 1600, 1200))) };
    case "record": {
      clearInterval(recording);
      if (body.what === "stop") return { token: "voice", name: "voice.ogg", size: 9_000, kind: "voice", mime: "audio/ogg", seconds: 5, waveform };
      let length = 0;
      if (body.what === "start" || body.what === "resume") recording = setInterval(() => tell("recording", { length: (length += 100), loud: 20 + Math.random() * 70 }), 100);
      return null;
    }
    case "send": {
      const quoted = lines.find(({ id }) => id === body.quote);
      const quote = quoted ? { id: quoted.id, from: quoted.from, mine: quoted.mine, text: quoted.text, kind: quoted.media?.kind ?? null, thumb: quoted.media?.thumb ?? null } : null;
      const going = (body.files ?? []) as { token: string; caption?: string; as?: string; width?: number; height?: number; thumb?: string }[];
      const album = going.length > 1 ? `ALBUM${sent}` : null;
      if (body.text) goes(body.chat, said(`s${++sent}`, null, body.text.trimEnd(), Date.now(), { state: "sending", quote }));
      for (const { token, caption, as, width, height, thumb } of going) {
        const file = files.get(token);
        const media: Media = token === "voice" ? { kind: "voice", seconds: 5, waveform } : { kind: (as ?? file?.kind ?? "document") as Media["kind"], name: token, width, height, thumb, size: 420_000 };
        goes(body.chat, said(`s${++sent}`, null, caption ?? "", Date.now(), { state: "sending", media, album: media.kind === "image" ? album : null, quote }));
      }
      return { chat: body.chat, ids: [] };
    }
    case "save":
      void emit("notice", { feature: "transfer", method: "saved", body: { id: Date.now(), name: line?.media?.name ?? "WhatsApp image.jpg", count: 1, folder: "Downloads" }, peer: null });
      return null;
    case "viewing":
      if (body.here && kept?.kind === "direct") setTimeout(() => tell("presence", { chat: kept.id, online: kept.id === CHARLES, last_seen: minutes(95) }), 200);
      return null;
    case "typing":
    case "detach":
    case "open":
      return null;
    default:
      return undefined;
  }
}

/** What the console can make happen. */
export const whatsapp = {
  waLinks: () => {
    Object.assign(state, { state: "online", step: null, linked: true, me });
    tellStatus();
  },
  waArrives: (to = MARY, text = "Are you coming on Saturday?") => {
    const id = `n${Date.now()}${Math.random()}`;
    (messages[to] ??= []).push(said(id, to === MARY ? mary : charles, text, Date.now()));
    const kept = chats.find((chat) => chat.id === to);
    if (kept) kept.unread += 1;
    changed(to, [id]);
  },
  waTyping: (to = CHARLES, from = "Charles") => tell("typing", { chat: to, from, state: "typing" }),
  waState: (now: string, error: string | null = null) => {
    Object.assign(state, { state: now, error });
    tellStatus();
  },
};
