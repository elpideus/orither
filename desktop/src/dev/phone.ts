// Pretend phones, so that the UI can be worked on in a plain browser. Only the
// dev server imports this, outside Tauri. Everything here is made-up sample data.

import { emit } from "@tauri-apps/api/event";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";

import { media, type PeerStatus } from "../core/link";

const minutes = (count: number) => Date.now() - count * 60_000;

function picture(seed: string, width = 300, height = 300) {
  const hash = [...seed].reduce((sum, letter) => (sum * 31 + letter.charCodeAt(0)) >>> 0, 7);
  const hue = hash % 360;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}"><defs><linearGradient id="g" x2="1" y2="1"><stop stop-color="hsl(${hue} 55% 55%)"/><stop offset="1" stop-color="hsl(${(hue + 50) % 360} 55% 32%)"/></linearGradient></defs><rect width="100%" height="100%" fill="url(#g)"/><circle cx="${hash % width}" cy="${hash % height}" r="${width / 5}" fill="#fff" opacity=".18"/></svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

/** Four seconds of silence, for a voice message to play. */
function silence(seconds = 4) {
  const rate = 8000;
  const bytes = new Uint8Array(44 + rate * seconds).fill(128);
  const view = new DataView(bytes.buffer);
  const text = (at: number, words: string) => [...words].forEach((letter, index) => view.setUint8(at + index, letter.charCodeAt(0)));
  text(0, "RIFF");
  view.setUint32(4, 36 + rate * seconds, true);
  text(8, "WAVEfmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, rate, true);
  view.setUint32(28, rate, true);
  view.setUint16(32, 1, true);
  view.setUint16(34, 8, true);
  text(36, "data");
  view.setUint32(40, rate * seconds, true);
  let binary = "";
  bytes.forEach((byte) => (binary += String.fromCharCode(byte)));
  return `data:audio/wav;base64,${btoa(binary)}`;
}

// Some people show no picture to anyone.
const noPicture = new Set(["15550003@s.whatsapp.net", "15550005@s.whatsapp.net"]);
media.url = (feature, method, body, peer) => {
  const asked = body as { id?: string; chat?: string };
  if (feature === "whatsapp" && method === "picture" && asked.id && noPicture.has(asked.id)) return "";
  if (feature === "whatsapp" && method === "file") return asked.id === "m2" ? silence() : picture(`${asked.chat}${asked.id}`, 640, 480);
  return picture(`${peer}${feature}${method}${JSON.stringify(body)}`, 200, 200);
};

const params = new URLSearchParams(location.search);

let peers: PeerStatus[] = [
  { id: "poco", device: { name: "POCO F7", kind: "phone" }, paired_at: Date.now() / 1000 - 86_400 * 30, online: true, route: "local" },
  { id: "work", device: { name: "Galaxy A55", kind: "phone" }, paired_at: Date.now() / 1000 - 86_400 * 4, online: true, route: "internet" },
];
if (params.has("one")) peers = peers.slice(0, 1);
let selected: string | null = "poco";

const threads = [
  { id: "1", address: "+39 333 123 4567", name: "Marta Rinaldi", snippet: "Ci vediamo alle otto?", date: minutes(8), unread: true },
  { id: "2", address: "Intesa", name: null, snippet: "Il tuo codice di verifica è 482913.", date: minutes(41), unread: true },
  { id: "3", address: "Poste", name: "Poste Italiane", snippet: "Il tuo pacco è in consegna oggi.", date: minutes(240), unread: false },
  { id: "4", address: "+39 347 987 6543", name: "Luca Ferretti", snippet: "Grazie mille!", date: minutes(2000), unread: false },
];

const chats = [
  { id: "a", title: "Famiglia", unread: 3, last: "Nonna: domenica pranzo da me", time: minutes(3) },
  { id: "b", title: "Giulia Rossi", unread: 0, last: "Ti mando i documenti stasera", time: minutes(55) },
  { id: "c", title: "Studio", unread: 1, last: "Marco: *riunione* spostata alle 15", time: minutes(120) },
  { id: "d", title: "Calcetto giovedì", unread: 0, last: "Giorgio: siamo in 9, manca uno", time: minutes(300) },
  { id: "e", title: "Luca Ferretti", unread: 0, last: "Ci vediamo alle 8 in stazione?", time: minutes(900) },
];

const notifications: Record<string, object[]> = {
  poco: [
    { key: "n1", app: "it.poste.postepay", label: "Poste Italiane", title: "Accesso", text: "Il tuo codice di accesso è 482 913", time: minutes(2), alert: false, quiet: false, picture: false, conversation: null },
    { key: "n2", app: "com.whatsapp", label: "WhatsApp", title: "Luca Ferretti", text: "Ci vediamo alle 8 in stazione?", time: minutes(14), alert: false, quiet: false, picture: true, conversation: "e" },
    { key: "n3", app: "com.amazon.mShop", label: "Amazon", title: "Consegna oggi", text: "Il tuo pacco arriva entro le 21", time: minutes(70), alert: false, quiet: true, picture: false, conversation: null },
  ],
  work: [
    { key: "w1", app: "com.microsoft.teams", label: "Teams", title: "Standup", text: "Spostato alle 15:00", time: minutes(9), alert: false, quiet: false, picture: false, conversation: null },
    { key: "w2", app: "com.google.android.gm", label: "Gmail", title: "Elena Bassi", text: "Re: preventivo cucina", time: minutes(130), alert: false, quiet: false, picture: true, conversation: null },
  ],
};

let calls: Record<string, object[]> = { poco: [], work: [] };

const replies: Record<string, unknown> = {
  "system.battery": { level: 82, charging: false },
  "system.about": { model: "POCO F7", android: "16", storage: { free: 148e9, total: 512e9 } },
  "sms.threads": threads,
  "sms.messages": [
    { id: "1", body: "Accedi con il codice qui sotto.", date: minutes(50), incoming: true },
    { id: "2", body: "Il tuo codice di verifica è 482913. Non condividerlo con nessuno.", date: minutes(41), incoming: true },
    { id: "3", body: "Fatto, grazie", date: minutes(40), incoming: false },
  ],
  "whatsapp.chats": { allowed: true, chats },
  // The browser has no WhatsApp Web of its own to show.
  "whatsapp.web": { state: "unsupported", unread: 4, error: null },
  "gallery.albums": [
    { id: "camera", name: "Camera", count: 2410 },
    { id: "shots", name: "Screenshots", count: 312 },
    { id: "wa", name: "WhatsApp Images", count: 988 },
  ],
  "files.roots": [{ name: "Phone storage", path: "/storage/emulated/0", free: 148e9, total: 512e9 }],
  "files.list": [
    { name: "DCIM", path: "/storage/emulated/0/DCIM", folder: true, size: 0, modified: minutes(30), mime: null },
    { name: "Download", path: "/storage/emulated/0/Download", folder: true, size: 0, modified: minutes(300), mime: null },
    { name: "Pictures", path: "/storage/emulated/0/Pictures", folder: true, size: 0, modified: minutes(900), mime: null },
    { name: "Contratto affitto.pdf", path: "/storage/emulated/0/Contratto affitto.pdf", folder: false, size: 2_400_000, modified: minutes(4000), mime: "application/pdf" },
    { name: "Matera.mp4", path: "/storage/emulated/0/Matera.mp4", folder: false, size: 840_000_000, modified: minutes(9000), mime: "video/mp4" },
  ],
  "clipboard.state": {
    enabled: true,
    history: [
      { id: 2, text: "Via Roma 12, Ostuni", files: [], from: "phone", time: minutes(4) },
      { id: 1, text: "https://orither.dev", files: [], from: "computer", time: minutes(12) },
    ],
  },
  "notifications.state": { enabled: true },
  "input.state": { supported: true, active: false },
  "hardware.devices": [
    { id: "microphone", on: false, blocked: null, setup: false },
    { id: "speaker", on: true, blocked: null, setup: false },
    { id: "camera", on: false, blocked: "Needs a one-time setup that asks for your password. After that it works after every restart.", setup: true },
  ],
  "calls.audio": { state: "unpaired", where: "computer", detail: null },
  "calls.contacts": [
    { id: "c1", name: "Elena Bassi", picture: true, numbers: [{ number: "+39 345 220 1876", label: "Mobile" }], apps: [{ data: "11", app: "com.whatsapp", appLabel: "WhatsApp", video: false }, { data: "12", app: "com.whatsapp", appLabel: "WhatsApp", video: true }] },
    { id: "c2", name: "Giorgio Conte", picture: false, numbers: [{ number: "+39 328 554 0921", label: "Mobile" }], apps: [{ data: "21", app: "org.telegram.messenger", appLabel: "Telegram", video: false }] },
    { id: "c3", name: "Marta Rinaldi", picture: true, numbers: [{ number: "+39 333 123 4567", label: "Mobile" }], apps: [{ data: "31", app: "com.whatsapp", appLabel: "WhatsApp", video: false }] },
    { id: "c4", name: "Studio dentistico Ferri", picture: false, numbers: [{ number: "+39 080 431 2290", label: "Work" }], apps: [] },
  ],
  "calls.sims": { sims: [{ id: "1", label: "Iliad" }, { id: "2", label: "TIM" }], preferred: null },
  "calls.recents": [
    { number: "+39 333 123 4567", name: "Marta Rinaldi", type: "missed", date: minutes(25), duration: 0, contact: "c3" },
    { number: "+39 02 8846 1120", name: null, type: "incoming", date: minutes(180), duration: 342, contact: null },
    { number: "+39 345 220 1876", name: "Elena Bassi", type: "outgoing", date: minutes(1500), duration: 96, contact: "c1" },
  ],
  "apps.list": ["Trenitalia", "Revolut", "Strava", "Telegram", "Spotify", "Gmail", "Maps", "Duolingo", "Notion", "Camera", "Keep", "Instagram", "Satispay", "Calendar", "Authy", "Firefox", "Settings", "Clock", "Calculator", "YouTube"].map((label) => ({
    package: `com.example.${label.toLowerCase().replace(" ", "")}`,
    label,
  })),
};

function gallery(offset: number, limit: number) {
  const total = 300;
  return Array.from({ length: Math.max(0, Math.min(limit, total - offset)) }, (_, index) => {
    const id = offset + index;
    return { id: String(id), name: `IMG_${id}.jpg`, date: minutes(id * 400), video: id % 11 === 3, width: 4000, height: 3000 };
  });
}

const announcePeers = () => void emit("peers", peers);

// Orither's own WhatsApp client, as its helper's stand-in has it: ?wa=native is linked,
// ?wa=link waits on a QR code, ?wa=code on a code to type; without it, WhatsApp Web is
// the page and Settings offers the choice. waArrives(), waTyping() and waLinks() act it out.
const ADA = "15550001@s.whatsapp.net";
const CHARLES = "15550002@s.whatsapp.net";
const MARY = "15550003@s.whatsapp.net";
const GROUP = "120363000000000001@g.us";
type WaMessage = { id: string; from: string; from_id: string; mine: boolean; text: string; at: number; media: object | null; quote: object | null; reactions: { emoji: string; mine: boolean }[]; state: string | null; forwarded: boolean; edited: boolean; deleted: boolean };
const said = (id: string, from: [string, string] | null, text: string, at: number, more: Partial<WaMessage> = {}): WaMessage => ({
  id,
  from: from ? from[1] : "You",
  from_id: from ? from[0] : ADA,
  mine: !from,
  text,
  at,
  media: null,
  quote: null,
  reactions: [],
  state: from ? null : "read",
  forwarded: false,
  edited: false,
  deleted: false,
  ...more,
});
const charles: [string, string] = [CHARLES, "Charles"];
const mary: [string, string] = ["999@lid", "Mary"];
const waMessages: Record<string, WaMessage[]> = {
  [CHARLES]: [
    said("m0", null, "Back from the marsh", minutes(55), { reactions: [{ emoji: "👍", mine: false }] }),
    said("m1", charles, "Tea at four?", minutes(50)),
    said("m2", charles, "", minutes(2), { media: { kind: "voice", mime: "audio/ogg; codecs=opus", seconds: 4, size: 6 }, quote: { id: "m1", from: "Charles", mine: false, text: "Tea at four?", kind: null } }),
  ],
  [MARY]: [said("h1", mary, "Hello from before.", minutes(300)), said("h2", mary, "Did the *herons* come back?", minutes(290))],
  [GROUP]: [
    said("g1", mary, "Saturday at seven, by the north pool", minutes(1_530)),
    said("g2", charles, "The nest", minutes(130), { media: { kind: "image", mime: "image/jpeg", size: 48_000, width: 640, height: 480 }, reactions: [{ emoji: "😍", mine: false }] }),
    said("g3", mary, "", minutes(128), { media: { kind: "sticker", mime: "image/webp", size: 30 } }),
    said("g4", null, "I'll bring the _good_ binoculars", minutes(126), { quote: { id: "g1", from: "Mary", mine: false, text: "Saturday at seven, by the north pool", kind: null } }),
    said("g5", [ "15550006@s.whatsapp.net", "Grace" ], "Route map for Saturday", minutes(60), { media: { kind: "document", mime: "application/pdf", name: "North pool walk.pdf", size: 1_240_000, pages: 3 } }),
  ],
  "15550004@s.whatsapp.net": [said("b1", ["15550004@s.whatsapp.net", "Bike club"], "Ride moved to Sunday", minutes(1_500))],
  "15550005@s.whatsapp.net": [said("o1", ["15550005@s.whatsapp.net", "Old landlord"], "The deposit is back", minutes(40_000))],
  "15550007@s.whatsapp.net": [said("k1", null, "Thanks, see you Monday", minutes(3_000), { state: "delivered" })],
  "15550008@s.whatsapp.net": [said("d1", ["15550008@s.whatsapp.net", "Dentist Ferri"], "Your appointment is on Thursday at 9:30", minutes(7_000))],
  "120363000000000002@g.us": [said("f1", ["15550009@s.whatsapp.net", "Mum"], "", minutes(20), { media: { kind: "image", mime: "image/jpeg", width: 480, height: 640 } }), said("f2", ["15550009@s.whatsapp.net", "Mum"], "Sunday lunch at ours?", minutes(19))],
};
const waChats = [
  { id: CHARLES, title: "Charles", kind: "direct", unread: 1, marked: false, pinned: true, archived: false, muted: false, number: "+15550002", members: 0 },
  { id: "120363000000000002@g.us", title: "Family", kind: "group", unread: 2, marked: false, pinned: false, archived: false, muted: false, number: null, members: 5 },
  { id: GROUP, title: "Heron Watch", kind: "group", unread: 0, marked: true, pinned: false, archived: false, muted: false, number: null, members: 4 },
  { id: MARY, title: "Mary", kind: "direct", unread: 2, marked: false, pinned: false, archived: false, muted: false, number: "+15550003", members: 0 },
  { id: "15550004@s.whatsapp.net", title: "Bike club", kind: "direct", unread: 0, marked: false, pinned: false, archived: false, muted: true, number: "+15550004", members: 0 },
  { id: "15550007@s.whatsapp.net", title: "Kofi Mensah", kind: "direct", unread: 0, marked: false, pinned: false, archived: false, muted: false, number: "+15550007", members: 0 },
  { id: "15550008@s.whatsapp.net", title: "Dentist Ferri", kind: "direct", unread: 0, marked: false, pinned: false, archived: false, muted: false, number: "+15550008", members: 0 },
  { id: "15550005@s.whatsapp.net", title: "Old landlord", kind: "direct", unread: 0, marked: false, pinned: false, archived: true, muted: false, number: "+15550005", members: 0 },
];
function waList() {
  const chats = waChats.map((chat) => {
    const last = waMessages[chat.id]?.at(-1);
    const kind = (last?.media as { kind?: string; name?: string } | null) ?? null;
    return { ...chat, at: last?.at ?? 0, last: last && { id: last.id, text: last.text, at: last.at, mine: last.mine, state: last.state, kind: kind?.kind ?? null, name: kind?.name ?? null, from: last.from, deleted: last.deleted } };
  });
  chats.sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.at - a.at);
  return { chats };
}
const wanted = params.get("wa");
const wa = {
  mode: wanted ? "native" : "web",
  understood: Boolean(wanted),
  receipts: true,
  notify: true,
  state: wanted === "native" ? "online" : wanted ? "linking" : "off",
  step: wanted === "link" ? { kind: "qr", code: "2@stand-in,not-a-real-code,made-up-for-the-preview" } : wanted === "code" ? { kind: "pair_code", code: "HERO-N123" } : null,
  error: null as string | null,
  linked: wanted === "native",
  me: wanted === "native" ? { id: ADA, name: "Ada", phone: "+15550001" } : null,
  unread: 0,
  missing: false,
} as Record<string, unknown>;
const waUnread = () => waChats.filter((chat) => !chat.archived && (chat.unread > 0 || chat.marked)).length;
const waTell = () => void emit("notice", { feature: "whatsapp", method: "client", body: { ...wa, unread: waUnread() }, peer: null });
const waUpdated = (chats: string[]) => void emit("notice", { feature: "whatsapp", method: "updated", body: { chats, unread: waUnread() }, peer: null });
const waLinks = () => {
  Object.assign(wa, { state: "online", step: null, linked: true, me: { id: ADA, name: "Ada", phone: "+15550001" } });
  waTell();
};
let waSent = 0;
function whatsappClient(method: string, body: Record<string, unknown>) {
  switch (method) {
    case "client":
      return { ...wa, unread: waUnread() };
    case "use":
      if (body.mode === "native") {
        if (!body.understood && !wa.understood) throw "Tick that you understand the risk first";
        Object.assign(wa, { mode: "native", understood: true, error: null });
        if (!wa.linked) {
          Object.assign(wa, { state: "linking", step: null });
          setTimeout(() => {
            Object.assign(wa, { step: { kind: "qr", code: "2@stand-in,not-a-real-code,made-up-for-the-preview" } });
            waTell();
          }, 500);
        } else wa.state = "online";
      } else Object.assign(wa, { mode: "web", state: "off", step: null });
      return { ...wa, unread: waUnread() };
    case "link":
      Object.assign(wa, { state: "linking", error: null, step: null });
      waTell();
      setTimeout(() => {
        wa.step = body.phone ? { kind: "pair_code", code: "HERO-N123" } : { kind: "qr", code: "2@stand-in,not-a-real-code,made-up-for-the-preview" };
        waTell();
      }, 500);
      return null;
    case "cancel":
      Object.assign(wa, { state: "off", step: null });
      waTell();
      return null;
    case "unlink":
      Object.assign(wa, { mode: "web", state: "off", step: null, linked: false, me: null });
      setTimeout(waTell, 300);
      return { confirmed: true };
    case "options":
      Object.assign(wa, body);
      waTell();
      return { ...wa, unread: waUnread() };
    case "list":
      return waList();
    case "messages": {
      const all = waMessages[body.chat as string] ?? [];
      const end = body.before ? all.findIndex(({ id }) => id === body.before) : all.length;
      return all.slice(Math.max(0, end - 60), end);
    }
    case "read": {
      const chat = waChats.find(({ id }) => id === body.chat);
      if (chat) Object.assign(chat, { unread: 0, marked: false });
      waUpdated([body.chat as string]);
      return null;
    }
    case "send": {
      const chat = body.chat as string;
      const id = `s${++waSent}`;
      const quoted = (waMessages[chat] ?? []).find((message) => message.id === body.quote);
      const file = body.file as string | null;
      const name = file?.split("/").pop();
      const media = file ? (/\.(jpe?g|png|webp)$/i.test(file) ? { kind: "image", mime: "image/jpeg", width: 640, height: 480 } : { kind: "document", name, mime: "application/octet-stream", size: 420_000 }) : null;
      const line = said(id, null, (body.text as string).trimEnd(), Date.now(), {
        state: "sent",
        media,
        quote: quoted ? { id: quoted.id, from: quoted.mine ? "You" : quoted.from, mine: quoted.mine, text: quoted.text, kind: null } : null,
      });
      (waMessages[chat] ??= []).push(line);
      waUpdated([chat]);
      setTimeout(() => {
        line.state = "delivered";
        waUpdated([chat]);
      }, 900);
      setTimeout(() => {
        line.state = "read";
        waUpdated([chat]);
      }, 2_400);
      return { id };
    }
    case "save":
      void emit("notice", { feature: "whatsapp", method: "saved", body: { name: "North pool walk.pdf", path: "/home/ada/Downloads/North pool walk.pdf" }, peer: null });
      return { path: "/home/ada/Downloads/North pool walk.pdf" };
    case "viewing":
      return null;
    default:
      return undefined;
  }
}

mockWindows("main");
// Orither's own updates: ?update=available, downloading, ready, current, failed or manual.
const updateNotes = "## What's new\n\n- Phones on the same Wi-Fi find each other faster\n- The gallery keeps its place after a photo is opened\n- Calls ring on every linked phone at once\n\n**Full changelog**: https://github.com/elpideus/orither/compare/v0.1.0...v0.2.0";
let update = {
  current: "0.1.0",
  phase: "current",
  release: null as null | object,
  progress: null as null | { done: number; total: number | null },
  checked: Date.now() - 12 * 60_000,
  error: null as string | null,
  auto: true,
  manual: null as string | null,
  asks_password: false,
};
{
  const wanted = params.get("update");
  const release = { version: "0.2.0", notes: updateNotes, date: Date.now() - 86_400_000, page: "https://github.com/elpideus/orither/releases/tag/v0.2.0" };
  if (wanted === "available" || wanted === "manual") update = { ...update, phase: "available", release, auto: wanted === "manual", manual: wanted === "manual" ? "This copy was not installed from a release, so it does not update itself." : null };
  if (wanted === "downloading") update = { ...update, phase: "downloading", release, progress: { done: 41e6, total: 96e6 } };
  if (wanted === "ready") update = { ...update, phase: "ready", release };
  if (wanted === "failed") update = { ...update, phase: "failed", error: "Could not reach GitHub. Check the internet connection." };
}

// AI tools: ?ai turns them on, ?ask has one wait for an answer.
const aiTools = [
  ["phones_list", "Phones", "List the phones", "read"],
  ["notifications_list", "Notifications", "Read notifications", "read"],
  ["notifications_dismiss", "Notifications", "Dismiss a notification", "act"],
  ["texts_threads", "Texts", "Read the list of texts", "read"],
  ["calls_answer", "Calls", "Answer a call", "act"],
  ["calls_dial", "Calls", "Dial a number", "act"],
  ["files_delete", "Files", "Delete a file", "act"],
].map(([name, area, title, kind]) => ({ name, area, title, kind, choice: kind === "read" ? "allow" : "ask" }));
type AiQuestion = { id: number; tool: string; title: string; kind: string; phrase: string; client: string; phone: string | null };
let ai = {
  enabled: params.has("ai") || params.has("ask"),
  tools: aiTools,
  asking: (params.has("ask")
    ? [{ id: 1, tool: "calls_dial", title: "Dial a number", kind: "act", phrase: "call +39 333 123 4567", client: "Claude Code", phone: "POCO F7" }]
    : []) as AiQuestion[],
  command: "/home/you/Applications/Orither-x86_64.AppImage --mcp",
};
let aiLog = params.has("ai") || params.has("ask")
  ? [
      { time: minutes(1), client: "Claude Code", tool: "calls_dial", phrase: "call +39 345 220 1876", kind: "act", outcome: "denied", detail: "You said no", phone: "POCO F7" },
      { time: minutes(3), client: "Claude Code", tool: "texts_threads", phrase: "read your list of texts", kind: "read", outcome: "done", detail: "Reading is allowed", phone: null },
      { time: minutes(9), client: "DemidoStudio", tool: "files_delete", phrase: "delete /storage/emulated/0/Download/old.pdf from your phone", kind: "act", outcome: "done", detail: "You allowed it", phone: null },
    ]
  : [];

function aiCall(method: string, body: Record<string, unknown>) {
  if (method === "enable") ai = { ...ai, enabled: Boolean(body.on) };
  if (method === "choose") ai = { ...ai, tools: ai.tools.map((tool) => (tool.name === body.tool ? { ...tool, choice: String(body.choice) } : tool)) };
  if (method === "answer") {
    ai = { ...ai, asking: ai.asking.filter(({ id }) => id !== body.id) };
    void emit("notice", { feature: "ai", method: "settled", body: { id: body.id }, peer: null });
    return true;
  }
  if (method === "log") return aiLog;
  if (method === "forget") aiLog = [];
  return ai;
}

function updates(method: string, body: Record<string, unknown>) {
  const changed = (next: typeof update) => {
    update = next;
    void emit("notice", { feature: "updates", method: "status", body: update, peer: null });
  };
  if (method === "auto") changed({ ...update, auto: Boolean(body.on) });
  if (method === "check") changed({ ...update, phase: "current", checked: Date.now(), error: null });
  if (method === "download" && update.release) {
    changed({ ...update, phase: "downloading", progress: { done: 0, total: 96e6 } });
    const tick = setInterval(() => {
      const done = Math.min((update.progress?.done ?? 0) + 12e6, 96e6);
      if (done >= 96e6) {
        clearInterval(tick);
        changed({ ...update, phase: "ready", progress: null });
      } else changed({ ...update, progress: { done, total: 96e6 } });
    }, 400);
  }
  if (method === "install") changed({ ...update, phase: "installing" });
  return update;
}

mockIPC(
  (command, payload) => {
    const args = (payload ?? {}) as { feature: string; method: string; body: Record<string, unknown>; peer?: string | null; id?: string };
    const phone = args.peer ?? selected ?? "poco";
    switch (command) {
      case "peers":
        return params.has("pair") ? [] : peers;
      case "selected":
        return selected;
      case "unlinked":
        return params.has("unlinked") ? ["POCO F7", "Pixel 8"] : [];
      case "forget_unlinked":
        return null;
      case "select":
        selected = args.id ?? null;
        return null;
      case "invite":
        return { code: "K7QM-2XPD", uri: "orither://pair/K7QM2XPDN4RT8VWYZ3F6HJ9CBG", expires_in_secs: 300 };
      case "theme":
        return params.has("light")
          ? { window: "#eff0f1", view: "#fcfcfc", button: "#fcfcfc", text: "#232627", dim: "#707d8a", accent: "#3daee9", on_accent: "#ffffff" }
          : params.has("pink")
            ? { window: "#171717", view: "#1c1c1c", button: "#252525", text: "#ebebeb", dim: "#a0a0a0", accent: "#e6a5d9", on_accent: "#341e30" }
            : null;
      case "plugin:dialog|open":
        return "/home/ada/Pictures/Heron at dawn.jpg";
      case "call": {
        const { feature, method, body } = args;
        if (feature === "updates") return updates(method, body);
        if (feature === "ai") return aiCall(method, body);
        if (feature === "whatsapp") {
          const answer = whatsappClient(method, body);
          if (answer !== undefined) return answer;
        }
        if (feature === "setup" && method === "devices") {
          const wanted = params.get("usb");
          if (wanted === null) return { adb: true, devices: [] };
          if (wanted === "held")
            return {
              adb: true,
              devices: [],
              held: [{ path: "1-9", name: "Xiaomi POCO F7" }],
              others: [
                { pid: 142854, port: 5040, program: "/home/ada/Android/Sdk/platform-tools/adb", parent: "systemd", age_secs: 18_600, stoppable: true },
                { pid: 3166, port: 5038, program: "adb", parent: "greenlit-android", age_secs: 21_000, stoppable: false },
              ],
            };
          if (wanted === "stuck") return { adb: true, devices: [], held: [{ path: "1-9", name: "Xiaomi POCO F7" }], others: [] };
          const state = wanted === "unauthorized" ? "unauthorized" : "ready";
          return { adb: true, devices: [{ serial: "R5CT1234", model: "Galaxy S24", state, app: wanted === "installed" ? "0.1.1" : null }] };
        }
        // The POCO's app is a version behind, the Galaxy's from before phones said theirs.
        if (feature === "setup" && method === "phone-app") {
          const installed = body.peer === "poco" ? "0.5.0" : null;
          return { installed, ours: "0.5.1", outdated: true, updating: false };
        }
        if (feature === "setup" && method === "update") {
          const peer = body.peer as string;
          const steps = ["download", "send", "restart"];
          steps.forEach((step, at) => setTimeout(() => void emit("notice", { feature: "setup", method: "updating", body: { peer, step }, peer: null }), at * 1200));
          setTimeout(() => {
            const failed = peer === "work" && params.has("updatefails");
            void emit("notice", failed
              ? { feature: "setup", method: "update-failed", body: { peer, error: "Orither on this phone is too old to update itself, and this computer cannot reach it any other way. Plug the phone in once and choose Update again, or allow After restarts in Orither on the phone. Later versions update with no cable." }, peer: null }
              : { feature: "setup", method: "updated", body: { peer, version: "0.5.1" }, peer: null });
          }, steps.length * 1200);
          return null;
        }
        if (feature === "gallery" && method === "items") return gallery(body.offset as number, body.limit as number);
        if (feature === "notifications" && method === "list") return notifications[phone] ?? [];
        if (feature === "calls" && method === "list") return { calls: calls[phone] ?? [] };
        if (feature === "calls" && ["answer", "decline", "hangup"].includes(method)) {
          const list = (calls[phone] ?? []) as { id: string; state: string; since: number }[];
          const next = list.map((entry) =>
            entry.id === body.id ? { ...entry, state: method === "answer" ? "active" : "ended", since: method === "answer" ? Date.now() : entry.since, can: { answer: false, decline: false, hangup: method === "answer" } } : entry,
          );
          calls = { ...calls, [phone]: next };
          void emit("notice", { feature: "calls", method: "changed", body: { calls: next }, peer: phone });
          if (method !== "answer") setTimeout(() => {
            calls = { ...calls, [phone]: [] };
            void emit("notice", { feature: "calls", method: "changed", body: { calls: [] }, peer: phone });
          }, 2000);
          return true;
        }
        if (phone === "work" && feature === "system" && method === "battery") return { level: 41, charging: true };
        if (phone === "work" && feature === "system" && method === "about") return { model: "Galaxy A55", android: "15", storage: { free: 61e9, total: 128e9 } };
        return replies[`${feature}.${method}`] ?? null;
      }
      default:
        return null;
    }
  },
  { shouldMockEvents: true },
);

// Lets things happen while the page is watched, from the console or the address bar.
const pretend = {
  smsArrives: () =>
    emit("notice", { feature: "sms", method: "received", body: { name: null, address: "Intesa", body: "Il tuo codice di verifica è 482913." }, peer: "poco" }),
  callRings: (phone = "work") => {
    calls = {
      ...calls,
      [phone]: [
        { id: "app:1", source: "app", app: "com.whatsapp", appLabel: "WhatsApp", name: "Marta Rinaldi", number: null, picture: true, video: false, state: "ringing", since: Date.now(), can: { answer: true, decline: true, hangup: false } },
      ],
    };
    void emit("notice", { feature: "calls", method: "changed", body: { calls: calls[phone] }, peer: phone });
  },
  goesAway: (phone = "work") => {
    peers = peers.map((peer) => (peer.id === phone ? { ...peer, online: !peer.online } : peer));
    announcePeers();
  },
  moves: (phone = "poco", route: PeerStatus["route"] = "nearby") => {
    peers = peers.map((peer) => (peer.id === phone ? { ...peer, route } : peer));
    announcePeers();
  },
  copies: () =>
    emit("notice", { feature: "transfer", method: "progress", body: { id: 1, name: "Matera.mp4", done: 320e6, total: 840e6, finished: false }, peer: null }),
  refusesClicks: (phone = "POCO F7") => emit("notice", { feature: "screen", method: "touch", body: { phone }, peer: null }),
  aiAsks: (phrase = "answer the call from Marta Rinaldi on WhatsApp") => {
    const question = { id: Date.now(), tool: "calls_answer", title: "Answer a call", kind: "act", phrase, client: "Claude Code", phone: null };
    ai = { ...ai, asking: [...ai.asking, question] };
    void emit("notice", { feature: "ai", method: "asking", body: question, peer: null });
  },
  waLinks,
  waArrives: (chat = MARY, text = "Are you coming on Saturday?") => {
    (waMessages[chat] ??= []).push(said(`n${Date.now()}`, chat === MARY ? mary : charles, text, Date.now()));
    const kept = waChats.find(({ id }) => id === chat);
    if (kept) kept.unread += 1;
    waUpdated([chat]);
  },
  waTyping: (chat = CHARLES) => emit("notice", { feature: "whatsapp", method: "typing", body: { chat, from_id: chat, state: "typing" }, peer: null }),
};
Object.assign(window, pretend);
if (params.has("ring")) setTimeout(() => pretend.callRings(), 600);
if (params.has("clicks")) setTimeout(() => void pretend.refusesClicks(), 600);
