// Pretend phones, so that the UI can be worked on in a plain browser. Only the
// dev server imports this, outside Tauri. Everything here is made-up sample data.

import { emit } from "@tauri-apps/api/event";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";

import { media, type PeerStatus } from "../core/link";
import { icon, picture } from "./made";
import { whatsapp, whatsappClient, whatsappMedia } from "./whatsapp";
import { cable, sees } from "./cable";
import { screens, wantsScreens } from "./screens";
import { devices, fleet, looksOf } from "./looks";
import diagnoses from "./diagnoses.json";
import { access, manyApps, themeOf, turnOn } from "./states";
import { show, shows } from "./showcase";
import { arrive, deletePhotos, dragged, files, gallery, pictureOf, play } from "./things";

const minutes = (count: number) => Date.now() - count * 60_000;

media.url = (feature, method, body, peer) =>
  feature === "whatsapp"
    ? whatsappMedia(method, body)
    : feature === "gallery" || feature === "files"
      ? pictureOf(feature, method, body as Record<string, unknown>)
      : feature === "apps"
        ? icon(JSON.stringify(body))
        : picture(`${peer}${feature}${method}${JSON.stringify(body)}`, 200, 200);

const params = new URLSearchParams(location.search);

// ?slow and ?slow=900: everything a phone answers takes that long, and so does every picture, to look at what shows until then.
const slow = params.has("slow") ? Number(params.get("slow")) || 2500 : 0;
const slowly = (answer: (command: string, payload?: unknown) => unknown) =>
  slow === 0
    ? answer
    : async (command: string, payload?: unknown) => {
        if (command === "peers" || command === "call") await new Promise((done) => setTimeout(done, slow));
        return answer(command, payload);
      };
if (slow) {
  const now = media.url;
  // vite.config.ts answers these. An address holds only so much, so a sound comes at once.
  media.url = (...asked) => {
    const address = now(...asked);
    return !address || address.length > 8000 || address.startsWith("blob:") ? address : `/slow/${slow}?to=${encodeURIComponent(address)}`;
  };
}

let peers: PeerStatus[] = [
  { id: "poco", device: { name: "POCO F7", kind: "phone" }, paired_at: Date.now() / 1000 - 86_400 * 30, online: true, route: "local", looks: looksOf("poco") },
  { id: "work", device: { name: "Galaxy A55", kind: "phone" }, paired_at: Date.now() / 1000 - 86_400 * 4, online: true, route: "internet", looks: looksOf("work") },
];
// ?fleet: phones of every form, from an old one to a tablet.
if (params.has("fleet")) peers = [...peers, ...fleet];
if (params.has("one")) peers = peers.slice(0, 1);
if (params.has("pair")) peers = [];
// ?away: the phone in the window is not connected. ?empty: it is, with only apps on it, and with ?empty=all not even those.
if (params.get("trouble") === "kept_apart") peers = peers.map((peer) => (peer.id === "poco" ? { ...peer, route: "relay" } : peer));
if (params.has("away") || params.has("removed")) peers = peers.map((peer) => (peer.id === "poco" ? { ...peer, online: false, route: null } : peer));
let selected: string | null = "poco";
if (shows) peers = peers.map((peer) => ({ ...peer, device: { ...peer.device, name: show.names[peer.id] ?? peer.device.name }, looks: { ...peer.looks, name: show.names[peer.id] ?? peer.looks.name, said: peer.looks.said && { ...peer.looks.said, maker: "Google", brand: "Google", model: "Pixel 9", code: "Pixel 9" } } }));

const threads = [
  { id: 1, address: "+393331234567", name: "Marta Rinaldi", snippet: "Ci vediamo alle otto?", date: minutes(8), unread: 2, reply: true },
  { id: 2, address: "Intesa", name: null, snippet: "Il tuo codice di verifica è 482913.", date: minutes(41), unread: 1, reply: false },
  { id: 3, address: "Poste", name: "Poste Italiane", snippet: "Il tuo pacco è in consegna oggi.", date: minutes(240), unread: 0, reply: false, why: "number" },
  { id: 4, address: "+393471234567", name: "Luca Ferretti", snippet: "Grazie mille!", date: minutes(2000), unread: 0, reply: true },
  { id: 5, address: "+390212345678", name: null, snippet: "La aspettiamo giovedì alle 9.", date: minutes(4200), unread: 0, reply: true },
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
    { key: "n4", app: "it.poste.postepay", label: "Poste Italiane", title: "Accredito", text: "Hai ricevuto un bonifico", time: minutes(95), alert: false, quiet: false, picture: false, conversation: null },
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
    { id: "camera", name: "Camera", folder: "DCIM/Camera", count: 2410 },
    { id: "card", name: "Camera", folder: "SD card/DCIM/Camera", count: 120 },
    { id: "shots", name: "Screenshots", folder: "Pictures/Screenshots", count: 312 },
    { id: "wa", name: "WhatsApp Images", folder: "Android/media/com.whatsapp/WhatsApp/Media/WhatsApp Images", count: 988 },
  ],
  "files.roots": [{ name: "Phone storage", path: "/storage/emulated/0", free: 148e9, total: 512e9 }],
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
    { id: "microphone", on: false, blocked: null, setup: false, how: { kind: "device", name: "Orither Microphone" } },
    { id: "speaker", on: true, blocked: null, setup: false, how: { kind: "device", name: "Orither Speaker" } },
    { id: "camera", on: false, blocked: "Needs a one-time setup that asks for your password. After that it works after every restart.", setup: true, how: null },
  ],
  "calls.audio": { state: "unpaired", where: "computer", prefers: "computer", here: true, detail: null },
  "calls.talk": true,
  "calls.contacts": [
    { id: "c1", name: "Elena Bassi", picture: true, numbers: [{ number: "+39 345 123 4567", label: "Mobile" }], apps: [{ data: "11", app: "com.whatsapp", appLabel: "WhatsApp", video: false }, { data: "12", app: "com.whatsapp", appLabel: "WhatsApp", video: true }] },
    { id: "c2", name: "Giorgio Conte", picture: false, numbers: [{ number: "+39 328 123 4567", label: "Mobile" }], apps: [{ data: "21", app: "org.telegram.messenger", appLabel: "Telegram", video: false }] },
    { id: "c3", name: "Marta Rinaldi", picture: true, numbers: [{ number: "+39 333 123 4567", label: "Mobile" }], apps: [{ data: "31", app: "com.whatsapp", appLabel: "WhatsApp", video: false }] },
    { id: "c4", name: "Studio dentistico Ferri", picture: false, numbers: [{ number: "+39 080 123 4567", label: "Work" }], apps: [] },
  ],
  "calls.sims": { sims: [{ id: "1", label: "Iliad" }, { id: "2", label: "TIM" }], preferred: null, country: "IT" },
  "calls.recents": [
    { number: "+393331234567", name: "Marta Rinaldi", type: "missed", date: minutes(25), duration: 0, contact: "c3" },
    { number: "0212345678", name: null, type: "incoming", date: minutes(180), duration: 342, contact: null },
    { number: "+393451234567", name: "Elena Bassi", type: "outgoing", date: minutes(1500), duration: 96, contact: "c1" },
  ],
  "apps.list": ["Trenitalia", "Revolut", "Strava", "Telegram", "Spotify", "Gmail", "Maps", "Duolingo", "Notion", "Camera", "Keep", "Instagram", "Satispay", "Calendar", "Authy", "Firefox", "Settings", "Clock", "Calculator", "YouTube"].map((label) => ({
    package: `com.example.${label.toLowerCase().replace(" ", "")}`,
    label,
  })),
};

if (shows) {
  Object.assign(replies, show.replies, { "sms.threads": show.threads, "sms.messages": show.messages, "whatsapp.chats": { allowed: true, chats: show.chats } });
  Object.assign(notifications, show.notes);
}

const announcePeers = () => void emit("peers", peers);

// ?helperless: the phone reads only the texts that arrive, and gives them names of its own.
if (params.has("helperless")) replies["sms.threads"] = threads.slice(0, 2).map((thread) => ({ ...thread, id: `new:${thread.address}` }));
/** Answering a text. ?answer=refused: the phone says no. ?answer=lost: it never says what came of it, though it was sent. ?answer=slow. */
async function answered({ thread, text }: Record<string, unknown>) {
  const how = params.get("answer");
  await new Promise((done) => setTimeout(done, how === "slow" ? 8000 : 900));
  if (how === "refused") {
    replies["sms.threads"] = (replies["sms.threads"] as typeof threads).map((one) => (one.id === thread ? { ...one, reply: false } : one));
    return { is: "refused", why: "Your phone lets Orither answer a text only while its notification is there. Answer this one on the phone." };
  }
  const send = () => void (replies["sms.messages"] = [...(replies["sms.messages"] as object[]), { id: Date.now(), body: text, date: Date.now(), incoming: false }]);
  if (how !== "lost") send();
  else setTimeout(() => (send(), void emit("notice", { feature: "sms", method: "received", body: { name: "Marta Rinaldi", address: "+39 333 123 4567", body: "ok" }, peer: "poco" })), 4000);
  return { is: how === "lost" ? "unknown" : "sent" };
}
if (params.has("empty")) {
  Object.assign(replies, { "sms.threads": [], "sms.messages": [], "whatsapp.chats": { allowed: true, chats: [] }, "gallery.albums": [], "clipboard.state": { enabled: true, history: [] }, "calls.recents": [], "calls.contacts": [] });
  if (params.get("empty") === "all") replies["apps.list"] = [];
  Object.assign(notifications, { poco: [], work: [] });
}
if (params.has("many")) {
  const long = "The parents of class 3B, the school trip, the bus and who still has to pay for it";
  Object.assign(replies, {
    "apps.list": manyApps,
    "sms.threads": Array.from({ length: 300 }, (_, index) => ({ id: index + 1, address: `+39 333 000 ${1000 + index}`, name: index === 0 ? long : `Contact ${index}`, snippet: "Una riga di testo che va avanti più a lungo di quanto ci stia", date: minutes(index * 90), unread: Number(index < 120) })),
    "calls.contacts": Array.from({ length: 5000 }, (_, index) => ({ id: `m${index}`, name: index === 0 ? long : `Contact ${index}`, picture: index % 3 === 0, numbers: [{ number: `+39 333 000 ${1000 + index}`, label: "Mobile" }], apps: [] })),
  });
  notifications.poco = Array.from({ length: 60 }, (_, index) => ({ key: `x${index}`, app: `com.example.app${index % 7}`, label: index % 7 ? `App ${index % 7}` : "The extremely long name some shops give their loyalty card application", title: `Title ${index}`, text: "A line of text that is longer than the column it has to fit in, by quite a lot of words", time: minutes(index * 3), alert: false, quiet: false, picture: false, conversation: null }));
  peers[0].device.name = "Maria Antonietta's old Xiaomi Redmi Note 13 Pro+ 5G";
}
// ?audio=none, failed, another, microphone or slow: where a call's sound can be heard.
const sounds: Record<string, object> = {
  none: { state: "unsupported", where: "phone", prefers: "computer", here: false, why: "computer", detail: "Call sound needs PipeWire on this computer." },
  failed: { state: "unpaired", where: "phone", prefers: "computer", here: true, why: "failed", detail: "The phone did not hand the sound over." },
  another: { state: "unpaired", where: "another", prefers: "computer", here: true, why: "another", detail: "This call's sound is on another computer." },
  microphone: { state: "unsupported", where: "phone", prefers: "computer", here: false, why: "microphone", detail: "Windows does not let apps use the microphone." },
  slow: { state: "disconnected", where: "phone", prefers: "computer", here: false, why: "slow-link", detail: "Bluetooth alone is too slow for a call's sound. It comes here again on Wi-Fi." },
};
const sound = sounds[params.get("audio") ?? ""];
if (sound) replies["calls.audio"] = sound;
// ?windows: what the phone's devices are there. ?windows=nocable: with no virtual cable for its microphone.
if (params.has("windows")) {
  const cable = params.get("windows") !== "nocable";
  replies["hardware.devices"] = [
    { id: "microphone", on: false, blocked: cable ? null : "Windows takes a microphone only through a virtual cable, and this computer has none.", setup: false, how: cable ? { kind: "cable", name: "CABLE Output (VB-Audio Virtual Cable)" } : { kind: "cable", get: "https://vb-audio.com/Cable/" } },
    { id: "speaker", on: true, blocked: null, setup: false, how: { kind: "copy" } },
    { id: "camera", on: false, stopped: true, blocked: null, setup: false, how: { kind: "device", name: "Orither Camera", restart: true } },
  ];
}

/** A phone nobody had linked shows up, as after a setup linked it. */
const joins = (name = "POCO F7") => {
  const id = `new${peers.length}`;
  peers = [...peers, { id, device: { name, kind: "phone" }, paired_at: Date.now() / 1000, online: true, route: "local", looks: { name, said: null, chosen: {} } }];
  announcePeers();
};

mockWindows("main");
// Orither's own updates: ?update=available, downloading, ready, current, failed or manual.
const updateNotes = "## What's new\n\n- Phones on the same Wi-Fi find each other faster\n- The gallery keeps its place after a photo is opened\n- Calls ring on every linked phone at once\n- **Orither has a website**, [elpideus.github.io/orither](https://elpideus.github.io/orither/), and its logo is in the `brand` folder\n\n**Full changelog**: https://github.com/elpideus/orither/compare/v0.1.0...v0.2.0";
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
      { time: minutes(1), client: "Claude Code", tool: "calls_dial", phrase: "call +39 345 123 4567", kind: "act", outcome: "denied", detail: "You said no", phone: "POCO F7" },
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

// Windows' firewall: ?firewall keeps phones out, ?firewall=all keeps everything out.
let firewall = { supported: params.has("firewall"), blocked: params.has("firewall"), fixable: params.get("firewall") !== "all" };

mockIPC(
  slowly((command, payload) => {
    const args = (payload ?? {}) as { feature: string; method: string; body: Record<string, unknown>; peer?: string | null; id?: string };
    const phone = args.peer ?? selected ?? "poco";
    switch (command) {
      case "peers":
        return peers;
      case "selected":
        return selected;
      case "started_afresh":
        return params.has("afresh") ? { account: params.get("afresh") || "none" } : null;
      case "select":
        selected = args.id!;
        return null;
      case "theme":
        return themeOf(params);
      case "plugin:dialog|open":
        return (payload as { options?: { multiple?: boolean } }).options?.multiple ? ["/home/ada/Pictures/Heron at dawn.jpg", "/home/ada/Pictures/Heron at dusk.jpg"] : "/home/ada/Pictures/Heron at dawn.jpg";
      case "call": {
        const { feature, method, body } = args;
        if (feature === "updates") return updates(method, body);
        if (feature === "ai") return aiCall(method, body);
        if (feature === "screens") return screens(method, body);
        if (feature === "whatsapp") {
          const answer = whatsappClient(method, body);
          if (answer !== undefined) return answer;
        }
        if (feature === "link") return method === "diagnose" ? diagnoses.find(({ reason }) => reason === (params.get("trouble") ?? (params.has("removed") ? "removed" : params.has("away") ? "no_answer" : "fine"))) ?? diagnoses[0] : null;
        if (feature === "firewall") {
          if (method === "allow") firewall = { ...firewall, blocked: false };
          return firewall;
        }
        if (feature === "logs") return null;
        if (feature === "devices") {
          const done = devices(method, body, peers);
          if (done.peers) {
            peers = done.peers;
            announcePeers();
          }
          return done.answer;
        }
        if (feature === "notifications" && method === "dismiss") return void pretend.noteGoes(String(body.key), args.peer ?? undefined);
        if (feature === "clipboard" && method === "forget") {
          const state = replies["clipboard.state"] as { history: { id: number }[] };
          replies["clipboard.state"] = { ...state, history: state.history.filter(({ id }) => body.id !== undefined && id !== body.id) };
          void emit("notice", { feature: "clipboard", method: "changed", body: null, peer: null });
          return null;
        }
        if (feature === "clipboard" && method === "text") return "pasted here";
        if (feature === "transfer" && method === "cancel") return pretend.copyEnds((body as { id: number }).id, "here");
        // The computer answers for itself; the rest needs the phone.
        const here = ["setup", "clipboard", "input", "hardware"].includes(feature) || ["notifications.state", "notifications.enable", "calls.audio"].includes(`${feature}.${method}`);
        if (!here && !peers.find(({ id }) => id === phone)?.online) throw "The phone is not connected";
        if (feature === "access" && method === "ask") {
          setTimeout(() => {
            turnOn(body.id as string, params);
            void emit("notice", { feature: "access", method: "changed", body: null, peer: phone });
          }, 2500);
          return { shown: "screen" };
        }
        if (feature === "access") {
          // ?old: an app from before phones could say.
          if (params.has("old")) throw "No such method";
          return access(params);
        }
        // The POCO's app is a version behind, the Galaxy's from before phones said theirs.
        // ?removed: the phone in the window is on the cable, and Orither is not on it any more.
        if (feature === "setup" && method === "gone") return params.has("removed");
        if (feature === "setup" && method === "replaced") return [];
        if (feature === "setup" && method === "phone-app") {
          return { installed: "0.7.0", ours: "0.7.1", outdated: true, updating: false };
        }
        if (feature === "setup" && method === "update") {
          const peer = body.peer as string;
          const steps = ["download", "send", "restart"];
          steps.forEach((step, at) => setTimeout(() => void emit("notice", { feature: "setup", method: "updating", body: { peer, step }, peer: null }), at * 1200));
          setTimeout(() => {
            const failed = peer === "work" && params.has("updatefails");
            void emit("notice", failed
              ? { feature: "setup", method: "update-failed", body: { peer, error: "A part of Orither is not running on this phone, and this computer cannot reach the phone any other way. Plug it in once and choose Update again, or allow After restarts in Orither on the phone." }, peer: null }
              : { feature: "setup", method: "updated", body: { peer, version: "0.7.1" }, peer: null });
          }, steps.length * 1200);
          return null;
        }
        if (feature === "setup") return cable(method, body, joins);
        if (feature === "sms" && method === "reply") return answered(body);
        if (feature === "sms" && method === "read") {
          replies["sms.threads"] = (replies["sms.threads"] as typeof threads).map((thread) => (thread.id === body.thread ? { ...thread, unread: 0 } : thread));
          void emit("notice", { feature: "sms", method: "changed", body: null, peer: phone });
          return true;
        }
        if (feature === "viewer") return method === "play" ? play(body as unknown as Parameters<typeof play>[0]) : null;
        if (feature === "gallery" && method === "items") return gallery(body.offset as number, body.limit as number);
        if (feature === "gallery" && method === "delete") return deletePhotos(body.ids as string[], () => void emit("notice", { feature: "gallery", method: "changed", body: null, peer: phone }));
        if (feature === "gallery" && method === "about") return { size: 3_400_000 };
        if (feature === "transfer" && method === "save") {
          const [first, ...others] = (body.files as { name: string }[]).map(({ name }) => `/home/ada/${body.folder ? "Desktop" : "Downloads"}/${name}`);
          void emit("notice", { feature: "transfer", method: "saved", body: { id: Date.now(), name: first.split("/").at(-1), count: others.length + 1, folder: body.folder ? "Desktop" : "Downloads" }, peer: null });
          return [first, ...others];
        }
        if (feature === "drag") return dragged(method, body.files as { size: number | null }[]);
        if (feature === "transfer" && method === "upload") return arrive(body.files as string[], body.folder as string);
        if (feature === "files") {
          const answer = files(method, body);
          if (answer !== undefined) return answer;
        }
        if (feature === "notifications" && method === "list") return notifications[phone] ?? [];
        if (feature === "calls" && method === "contacts") return (replies["calls.contacts"] as object[]).slice(0, body.limit as number);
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
        if (params.get("trouble") === "silent" && feature === "system") return new Promise(() => {});
        if (phone === "work" && feature === "system" && method === "battery") return { level: 41, charging: true };
        if (phone === "work" && feature === "system" && method === "about") return { model: "Galaxy A55", android: "15", storage: { free: 61e9, total: 128e9 } };
        if (feature === "hardware" && method === "set") return changeDevice(body.id as string, { on: body.on });
        if (feature === "hardware" && method === "setup") return changeDevice(body.id as string, { on: true, blocked: null, setup: false, how: { kind: "device", name: "Orither Camera" } });
        return replies[`${feature}.${method}`] ?? null;
      }
      default:
        return null;
    }
  }),
  { shouldMockEvents: true },
);

function changeDevice(id: string, now: object) {
  const devices = replies["hardware.devices"] as { id: string }[];
  replies["hardware.devices"] = devices.map((device) => (device.id === id ? { ...device, ...now } : device));
  return null;
}

// Lets things happen while the page is watched, from the console or the address bar.
const pretend = {
  smsArrives: () =>
    emit("notice", { feature: "sms", method: "received", body: shows ? show.code : { name: null, address: "Intesa", body: "Il tuo codice di verifica è 482913." }, peer: "poco" }),
  /** A notification comes, or an old one says something new. */
  noteComes: (key = `now${Date.now()}`, title = "Biglietto pronto", phone = "poco") =>
    emit("notice", { feature: "notifications", method: "posted", body: { key, app: "it.trenitalia.app", label: "Trenitalia", title, text: "Il tuo treno parte dal binario 4", time: Date.now(), alert: false, quiet: false, picture: false, conversation: null, ...(shows ? show.arrives : {}) }, peer: phone }),
  noteGoes: (key: string, phone = "poco") => emit("notice", { feature: "notifications", method: "removed", body: { key }, peer: phone }),
  /** The person reads them on the phone. */
  readsTexts: () => {
    replies["sms.threads"] = (replies["sms.threads"] as typeof threads).map((thread) => ({ ...thread, unread: 0 }));
    void emit("notice", { feature: "notifications", method: "removed", body: { key: "sms" }, peer: "poco" });
  },
  /** Somebody new on the phone. With `quiet` it says nothing of it, as phones before 0.7. */
  meets: (name = "Bruno Aloisi", quiet = false) => {
    replies["calls.contacts"] = [{ id: name, name, picture: false, numbers: [{ number: "+39 320 555 0142", label: "Mobile" }], apps: [] }, ...(replies["calls.contacts"] as object[])];
    if (!quiet) void emit("notice", { feature: "calls", method: "contacts-changed", body: null, peer: "poco" });
  },
  callRings: (phone = "work") => {
    calls = {
      ...calls,
      [phone]: [
        { id: "app:1", source: "app", app: "com.whatsapp", appLabel: "WhatsApp", name: "Marta Rinaldi", number: null, picture: true, video: false, state: "ringing", since: Date.now(), can: { answer: true, decline: true, hangup: false }, ...(shows ? show.call : {}) },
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
  copies: (count = 1) => emit("notice", { feature: "transfer", method: "progress", body: { id: count, name: "Matera.mp4", index: count - 1, count, done: 320e6, total: 840e6 }, peer: null }),
  copyEnds: (count = 1, cancelled: "here" | "there" | null = "there", arrived = count - 1) =>
    emit("notice", { feature: "transfer", method: "ended", body: { id: count, cancelled, name: "Matera.mp4", arrived, count }, peer: null }),
  fileSaved: (name = "Matera.mp4") => emit("notice", { feature: "transfer", method: "saved", body: { id: Date.now(), name, count: 1, folder: "Downloads" }, peer: null }),
  fileFails: (error = "Contratto firmato.pdf: There is not enough room on your phone") => emit("notice", { feature: "transfer", method: "failed", body: { error }, peer: null }),
  helperFails: (network = true) =>
    emit("notice", {
      feature: "helper",
      method: "failed",
      body: network
        ? { error: "Wireless debugging was not allowed on your phone's network. Allow it there, or plug the phone in once.", network, phone: "poco" }
        : { error: "Developer options are off on your phone. Turn them on again, with USB debugging, so that all of Orither can start.", network, phone: "poco" },
      peer: null,
    }),
  /** "Stop" on the phone's own notice, while a program here uses the device. */
  stopsDevice: (id = "speaker") => {
    changeDevice(id, { on: false });
    void emit("notice", { feature: "hardware", method: "failed", body: { id, error: `The ${id} on your phone was stopped. Turn it on here to use it again.`, stopped: true }, peer: null });
    void emit("notice", { feature: "hardware", method: "changed", body: null, peer: null });
  },
  /** Another computer opens the same app, or the phone's screen where only one can have it. */
  takesWindow: (app: { package: string; label: string } | null = { package: "com.whatsapp", label: "WhatsApp" }) =>
    emit("notice", { feature: "screen", method: "gone", body: { id: app?.package ?? "mirror", title: `${app?.label ?? "POCO F7's screen"} is on another computer`, detail: "Open it here again to bring it back.", problem: false, again: { app } }, peer: null }),
  takesCamera: () => {
    changeDevice("camera", { on: false, stopped: true, taken: true });
    void emit("notice", { feature: "hardware", method: "failed", body: { id: "camera", error: "Another computer uses your phone's camera now. Turn it on here to take it back.", stopped: true }, peer: null });
    void emit("notice", { feature: "hardware", method: "changed", body: null, peer: null });
  },
  refusesClicks: (phone = "POCO F7") => emit("notice", { feature: "screen", method: "touch", body: { phone }, peer: null }),
  asksForScreen: (method: "asking" | "allowed" | "refused" | "closed" = "asking", phone = "poco") => emit("notice", { feature: "screen", method, body: { session: "1" }, peer: phone }),
  aiAsks: (phrase = "answer the call from Marta Rinaldi on WhatsApp") => {
    const question = { id: Date.now(), tool: "calls_answer", title: "Answer a call", kind: "act", phrase, client: "Claude Code", phone: null };
    ai = { ...ai, asking: [...ai.asking, question] };
    void emit("notice", { feature: "ai", method: "asking", body: question, peer: null });
  },
  wantsScreens,
  ...whatsapp,
};
Object.assign(window, pretend, { joins, sees });
if (params.has("ring")) setTimeout(() => pretend.callRings(), 600);
if (params.has("clicks")) setTimeout(() => void pretend.refusesClicks(), 600);
