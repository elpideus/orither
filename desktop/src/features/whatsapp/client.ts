import { useEffect, useSyncExternalStore } from "react";

import { call, media, useNotice } from "../../core/link";
import { readable } from "./readable";

/** Orither's own WhatsApp client, and which WhatsApp the page is, as the computer says. */
export interface Client {
  mode: "web" | "native";
  /** Whether the person ticked that they understand their account could be banned. Until then nothing links. */
  understood: boolean;
  receipts: boolean;
  notify: boolean;
  state: "off" | "linking" | "connecting" | "online" | "failed";
  /** What linking waits for: a QR code to scan, or a code to type on the phone. */
  step: { kind: "qr" | "pair_code"; code: string } | null;
  error: string | null;
  linked: boolean;
  me: { id: string; name: string; phone: string } | null;
  /** How many chats have something unread. */
  unread: number;
  /** This copy of Orither has no helper, so the client cannot link. */
  missing: boolean;
}

export type Tick = "sending" | "failed" | "sent" | "delivered" | "read" | "played";

export interface Last {
  id: string;
  text: string;
  at: number;
  mine: boolean;
  state: Tick | null;
  kind: Media["kind"] | null;
  name: string | null;
  from: string;
  deleted: boolean;
  /** What only the phone shows, in words. */
  elsewhere: string | null;
  waiting: boolean;
}

export interface NativeChat {
  id: string;
  /** Every id WhatsApp ever named it by; its own is one. */
  ids: string[];
  title: string;
  kind: "direct" | "group";
  unread: number;
  /** Marked unread, here or on the phone. */
  marked: boolean;
  pinned: boolean;
  archived: boolean;
  muted: boolean;
  at: number;
  last: Last | null;
  /** What was typed in it and not sent. */
  draft: string;
  number: string | null;
  members: number;
}

export interface Media {
  kind: "image" | "video" | "gif" | "voice" | "audio" | "document" | "sticker" | "location" | "contact" | "poll";
  mime?: string | null;
  size?: number | null;
  seconds?: number | null;
  width?: number | null;
  height?: number | null;
  /** A tiny picture, in base64, to show before the file comes. */
  thumb?: string | null;
  /** A better copy than the one that came first. */
  better?: boolean;
  name?: string | null;
  pages?: number | null;
  /** A video recorded in the chat, which WhatsApp shows as a circle. */
  round?: boolean;
  /** How loud a voice message is along its length: 64 bytes up to 100, in base64. */
  waveform?: string | null;
  /** A sticker only WhatsApp's apps can move. */
  lottie?: boolean;
  lat?: number;
  lng?: number;
  live?: boolean;
  address?: string | null;
  contacts?: { name: string | null; numbers: string[] }[];
  question?: string | null;
  answers?: string[];
  multiple?: boolean;
}

export interface Quote {
  id: string;
  from: string;
  mine: boolean;
  text: string;
  kind: Media["kind"] | null;
  thumb: string | null;
}

export interface Message {
  id: string;
  from: string;
  from_id: string;
  mine: boolean;
  text: string;
  at: number;
  media: Media | null;
  /** The album it is part of. */
  album: string | null;
  link: { url: string; title: string | null; description: string | null; thumb: string | null } | null;
  /** The people "@…" in its text names, by what follows the @. */
  mentions: { user: string; name: string; id: string }[];
  quote: Quote | null;
  reactions: { emoji: string; mine: boolean; from: string }[];
  votes: { from: string; mine: boolean; answers: string[] }[];
  state: Tick | null;
  /** Why it was not sent. */
  error: string | null;
  /** What only the phone shows, in words. */
  elsewhere: string | null;
  /** It came unreadable, and was asked for again. */
  waiting: boolean;
  forwarded: boolean;
  edited: boolean;
  deleted: boolean;
}

/** A tiny store that React components can subscribe to. */
export function store<T>(initial: T) {
  let value = initial;
  const listeners = new Set<() => void>();
  return {
    get: () => value,
    set(next: T) {
      value = next;
      listeners.forEach((notify) => notify());
    },
    subscribe(notify: () => void) {
      listeners.add(notify);
      return () => void listeners.delete(notify);
    },
  };
}

const client = store<Client | undefined>(undefined);
let asked = false;

/** The client's state, kept up to date. */
export function useClient(): Client | undefined {
  useEffect(() => {
    if (asked) return;
    asked = true;
    void call<Client>("whatsapp", "client").then((fetched) => client.get() ?? client.set(fetched), () => (asked = false));
  }, []);
  useNotice<Client>("whatsapp", "client", client.set);
  return useSyncExternalStore(client.subscribe, client.get);
}

/** Tells the computer which WhatsApp the page is. */
export async function choose(mode: Client["mode"], understood = false) {
  client.set(await call<Client>("whatsapp", "use", { mode, understood }));
}

export interface Updated {
  /** The chats that changed, and which of their messages: null for all of them. */
  chats: { id: string; lines: string[] | null }[];
  all?: boolean;
}

const chats = store<NativeChat[] | undefined>(undefined);
let fetching = false;
let stale = false;

/** Asks for the chats again. One that is as it was stays the same object, so its row is not drawn again. */
async function reloadChats() {
  stale = true;
  if (fetching) return;
  fetching = true;
  while (stale) {
    stale = false;
    const fetched = await call<{ chats: NativeChat[] }>("whatsapp", "list").catch(() => null);
    if (!fetched) break;
    const before = new Map(chats.get()?.map((chat) => [chat.id, chat]));
    chats.set(readable(fetched.chats).map((chat) => same(before.get(chat.id), chat)));
  }
  fetching = false;
}

/** The one there was, if the new one says the same. */
export function same<T>(before: T | undefined, now: T): T {
  return before !== undefined && JSON.stringify(before) === JSON.stringify(now) ? before : now;
}

export function useNativeChats(): NativeChat[] | undefined {
  useEffect(() => void reloadChats(), []);
  useNotice("whatsapp", "updated", reloadChats);
  useNotice("whatsapp", "client", reloadChats);
  return useSyncExternalStore(chats.subscribe, chats.get);
}

/** The chat and the message in it that the page should open. */
interface Wanted {
  chat: string;
  message?: string;
}

/** The chat the page should open, as asked from elsewhere: the home tile, or a notification. */
const wanted = store<Wanted | null>(null);

export function wantChat(chat: string, message?: string) {
  wanted.set({ chat, message });
}

export function useWantedChat(): [Wanted | null, () => void] {
  return [useSyncExternalStore(wanted.subscribe, wanted.get), nothingWanted];
}

const nothingWanted = () => wanted.set(null);

/** Each picture's version, which changes when WhatsApp says it changed. */
const versions = store<Record<string, number>>({});

export function usePictureVersions() {
  useNotice<{ id: string }>("whatsapp", "picture", ({ id }) => versions.set({ ...versions.get(), [id]: (versions.get()[id] ?? 0) + 1 }));
  return useSyncExternalStore(versions.subscribe, versions.get);
}

export const pictureOf = (id: string, version = 0) => media.url("whatsapp", "picture", { id, v: version });

/** Where a message's file is served from, once it was fetched. A better copy of a picture is another file. */
export const fileOf = (chat: string, { id, media: carries }: Message) => media.url("whatsapp", "file", { chat, id, better: carries?.better });

export const NOT_AFFILIATED = "Orither is not affiliated with WhatsApp.";
export const RISK =
  "This is not WhatsApp's own program. WhatsApp's terms name unofficial apps among the things that can get an account banned, and using Orither's own client is at your own risk.";
