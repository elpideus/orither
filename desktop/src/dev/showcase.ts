// ?show: the pretend phone as the website, the film and the screenshots show it. English, with people,
// photos and apps of nobody's: the photos were drawn for this (show/), and the apps do not exist.

import {
  BookOpen, Bird, Calculator, CalendarDays, Camera, ChefHat, Clock, CloudSun, Compass, FileText, Footprints, Headphones, Image, Landmark, Languages,
  Leaf, type LucideIcon, Mail, MapPin, MessageCircle, MessageSquareText, Music, NotebookPen, Package, Settings, TrainFront, Trophy, Tv, Wallet,
} from "lucide-react";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";

export const shows = new URLSearchParams(location.search).has("show");

const minutes = (count: number) => Date.now() - count * 60_000;

/* Photos */
const photos = Object.values(import.meta.glob<string>("./show/*.webp", { eager: true, query: "?url", import: "default" }));
/** How each is held, in the order of their names: landscape, portrait, wide or square. */
const HELD = "lplpllwlspllplpwspllslpwlll".padEnd(28, "l").split("") as (keyof typeof SIZES)[];
const SIZES = { l: [4000, 3000], p: [3000, 4000], w: [4000, 2250], s: [3000, 3000] };
export const PHOTOS = photos.length;
export const sizeOfPhoto = (id: number) => SIZES[HELD[id % PHOTOS]];
export const photo = (id: number) => photos[id % PHOTOS];

/** One of the photos for whatever asks for a picture of this shape, always the same one for the same `seed`. */
export function photoFor(seed: string, width: number, height: number) {
  const hash = [...seed].reduce((sum, letter) => (sum * 31 + letter.charCodeAt(0)) >>> 0, 7);
  const held = width > height * 1.1 ? "l" : height > width * 1.1 ? "p" : "";
  const like = photos.filter((_, at) => !held || HELD[at] === held);
  return like[(hash >>> 4) % like.length];
}

/* Apps */
const APPS: Record<string, [LucideIcon, string, string]> = {
  Mail: [Mail, "#e4573d", "#b93420"],
  Railway: [TrainFront, "#2f7de1", "#1c57ab"],
  Calendar: [CalendarDays, "#3f8cff", "#2563c9"],
  Camera: [Camera, "#4a4f57", "#2b2e33"],
  Ledger: [Landmark, "#1b7f6b", "#0f5447"],
  Wander: [MapPin, "#36a852", "#1f7a37"],
  Tempo: [Music, "#e0467c", "#a82457"],
  Field: [Bird, "#c98a2b", "#8f5c12"],
  Notes: [NotebookPen, "#f0b429", "#c78708"],
  Skies: [CloudSun, "#46a6e8", "#2374b5"],
  Pantry: [ChefHat, "#d96b3b", "#a34519"],
  Chapter: [BookOpen, "#7a5cf0", "#4f35b8"],
  Wavelength: [Headphones, "#8b4fd9", "#5d2ba6"],
  Parcel: [Package, "#a9743f", "#744a20"],
  Stride: [Footprints, "#ef5b5b", "#b93131"],
  Clock: [Clock, "#5b6472", "#363c46"],
  Compass: [Compass, "#2ba6a0", "#17736e"],
  Fern: [Leaf, "#5aa845", "#36752a"],
  Wallet: [Wallet, "#4b57d6", "#2c36a0"],
  Lingua: [Languages, "#5fb324", "#3c7a10"],
  Calculator: [Calculator, "#6c7380", "#434851"],
  Matchday: [Trophy, "#d9a324", "#9c6f0a"],
  Reel: [Tv, "#d13f4f", "#95222f"],
  Messages: [MessageSquareText, "#3b82f6", "#1d56b8"],
  WhatsApp: [MessageCircle, "#2bb673", "#15804b"],
  Gallery: [Image, "#ea7b3f", "#b04c17"],
  Documents: [FileText, "#5689d6", "#325fa3"],
  Settings: [Settings, "#7b8190", "#4c515d"],
};
const packageOf = (label: string) => (label === "WhatsApp" ? "com.whatsapp" : `com.example.${label.toLowerCase()}`);
const icons = new Map<string, string>();

/** The icon of the app somebody asks for, by its package. */
export function iconOf(body: string) {
  const label = Object.keys(APPS).find((label) => body.includes(`"${packageOf(label)}"`));
  if (!label) return undefined;
  if (!icons.has(label)) {
    const [Icon, light, dark] = APPS[label];
    const sign = renderToStaticMarkup(createElement(Icon, { x: 48, y: 48, size: 96, color: "#fff", strokeWidth: 1.9 }));
    icons.set(label, `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="192" height="192"><defs><linearGradient id="g" x2="0" y2="1"><stop stop-color="${light}"/><stop offset="1" stop-color="${dark}"/></linearGradient></defs><circle cx="96" cy="96" r="92" fill="url(#g)"/>${sign}</svg>`)}`);
  }
  return icons.get(label);
}

const note = (key: string, app: string, title: string, text: string, age: number, more: object = {}) => ({ key, app: packageOf(app), label: app, title, text, time: minutes(age), alert: false, quiet: false, picture: false, conversation: null, ...more });

export const show = {
  names: { poco: "Ada's phone", work: "Work phone" } as Record<string, string>,
  threads: [
    { id: 1, address: "+447700900123", name: "Grace Hopper", snippet: "Platform 4, I kept you a seat", date: minutes(6), unread: 1, reply: true },
    { id: 2, address: "Ledger", name: null, snippet: "Your sign-in code is 482913.", date: minutes(2), unread: 1, reply: false },
    { id: 3, address: "+447700900145", name: "Dentist Ferri", snippet: "See you on Thursday at 9:30.", date: minutes(1_500), unread: 0, reply: true },
    { id: 4, address: "Parcel", name: "Parcel", snippet: "It is with your neighbour at number 12.", date: minutes(2_900), unread: 0, reply: false, why: "number" },
    { id: 5, address: "+447700900178", name: "Kofi Mensah", snippet: "Thank you both, what an evening", date: minutes(4_300), unread: 0, reply: true },
  ],
  messages: [
    { id: "1", body: "The 00:12 is running after all", date: minutes(31), incoming: true },
    { id: "2", body: "Good. Leaving now, save me a seat?", date: minutes(28), incoming: false },
    { id: "3", body: "Platform 4, I kept you a seat", date: minutes(6), incoming: true },
  ],
  chats: [
    { id: "a", title: "Family", unread: 3, last: "Mum: Sunday lunch at ours?", time: minutes(4) },
    { id: "b", title: "Charles", unread: 0, last: "Tea at four?", time: minutes(52) },
  ],
  notes: {
    poco: [
      note("n1", "Ledger", "Sign in", "Your code is 482 913", 2),
      note("n2", "WhatsApp", "Mum", "Sunday lunch at ours?", 4, { picture: true, conversation: "a" }),
      note("n3", "Railway", "00:12 to Hastings", "Now leaves from platform 4", 12),
      note("n4", "Parcel", "Arriving tomorrow", "Between two and three, no need to sign", 48, { quiet: true }),
      note("n5", "Field", "Heron, north pool", "Mary added a sighting", 75),
    ],
    work: [note("w1", "Calendar", "Stand-up", "Moved to 15:00", 9), note("w2", "Mail", "Elena Bassi", "Re: the kitchen drawings", 130, { picture: true })],
  } as Record<string, object[]>,
  replies: {
    "system.about": { model: "Pixel 9", android: "16", storage: { free: 148e9, total: 256e9 } },
    "gallery.albums": [
      { id: "camera", name: "Camera", folder: "DCIM/Camera", count: 1_204 },
      { id: "shots", name: "Screenshots", folder: "Pictures/Screenshots", count: 96 },
      { id: "wa", name: "WhatsApp Images", folder: "Android/media/com.whatsapp/WhatsApp/Media/WhatsApp Images", count: 412 },
    ],
    "files.roots": [{ name: "Phone storage", path: "/storage/emulated/0", free: 148e9, total: 256e9 }],
    "clipboard.state": {
      enabled: true,
      history: [
        { id: 4, text: "Marsh Lane 1, then left at the weir", files: [], from: "phone", time: minutes(3) },
        { id: 3, text: "https://example.org/hides/north-pool", files: [], from: "computer", time: minutes(12) },
        { id: 2, text: "Two loaves, oat milk, basil, the good biscuits", files: [], from: "phone", time: minutes(55) },
        { id: 1, text: "+44 7700 900123", files: [], from: "computer", time: minutes(140) },
      ],
    },
    "hardware.devices": [
      { id: "microphone", on: true, blocked: null, setup: false, how: { kind: "device", name: "Orither Microphone" } },
      { id: "speaker", on: true, blocked: null, setup: false, how: { kind: "device", name: "Orither Speaker" } },
      { id: "camera", on: true, blocked: null, setup: false, how: { kind: "device", name: "Orither Camera" } },
    ],
    "calls.contacts": [
      ["Beatrix Potter", "0111"], ["Charles", "0156"], ["Dentist Ferri", "0145"], ["Grace Hopper", "0123"], ["Kofi Mensah", "0178"], ["Mary", "0134"], ["Mum", "0100"], ["Theo", "0167"],
    ].map(([name, end], at) => ({ id: `c${at}`, name, picture: at % 3 !== 2, numbers: [{ number: `+44 7700 90${end}`, label: "Mobile" }], apps: at % 2 ? [{ data: `${at}1`, app: "com.whatsapp", appLabel: "WhatsApp", video: false }, { data: `${at}2`, app: "com.whatsapp", appLabel: "WhatsApp", video: true }] : [] })),
    "calls.sims": { sims: [{ id: "1", label: "Home" }], preferred: null, country: "GB" },
    "calls.recents": [
      { number: "+447700900100", name: "Mum", type: "missed", date: minutes(25), duration: 0, contact: "c6" },
      { number: "+447700900123", name: "Grace Hopper", type: "outgoing", date: minutes(180), duration: 342, contact: "c3" },
      { number: "+447700900145", name: "Dentist Ferri", type: "incoming", date: minutes(1_500), duration: 96, contact: "c2" },
      { number: "+447700900178", name: "Kofi Mensah", type: "incoming", date: minutes(2_880), duration: 1_260, contact: "c4" },
    ],
    "apps.list": Object.keys(APPS).map((label) => ({ package: packageOf(label), label })),
  } as Record<string, unknown>,
  call: { name: "Mum", app: "com.whatsapp", appLabel: "WhatsApp" },
  code: { name: null, address: "Ledger", body: "Your sign-in code is 482913." },
  arrives: { app: packageOf("Railway"), label: "Railway", title: "00:12 to Hastings", text: "Now leaves from platform 4" },
  /** What a chat holds to try every case, and nobody has in theirs. */
  hidden: ["f0", "o1", "w1", "k1", "c1", "m5"],
  files: [
    ["Boarding pass.pdf", "application/pdf", 240_000, 300],
    ["Heron at dawn.jpg", "image/jpeg", 3_100_000, 420],
    ["Marsh walk.mp4", "video/mp4", 340_000_000, 1_900],
    ["North pool hide.jpg", "image/jpeg", 2_900_000, 2_300],
    ["Rental agreement.pdf", "application/pdf", 2_400_000, 4_000],
    ["Shopping.txt", "text/plain", 180, 5_200],
    ["Voice note.m4a", "audio/mp4", 420_000, 9_200],
  ] as [string, string, number, number][],
};
