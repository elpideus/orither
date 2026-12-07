import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";

import { call, media, useNotice } from "../../core/link";

/** Orither's own WhatsApp client, the opt-in one, as the computer says it is. */
export interface Client {
  mode: "web" | "native";
  /** Whether the person ticked that they understand their account could be banned. */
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
}

export interface NativeChat {
  id: string;
  title: string;
  kind: "direct" | "group";
  unread: number;
  /** Marked unread on the phone. */
  marked: boolean;
  pinned: boolean;
  archived: boolean;
  muted: boolean;
  at: number;
  last: Last | null;
  number: string | null;
  members: number;
}

export type Tick = "sent" | "delivered" | "read" | "played";

export interface Media {
  kind: "image" | "video" | "gif" | "voice" | "audio" | "document" | "sticker" | "location" | "contact" | "poll";
  mime?: string | null;
  size?: number | null;
  seconds?: number | null;
  width?: number | null;
  height?: number | null;
  /** A tiny JPEG, in base64, to show before the file comes. */
  thumb?: string | null;
  name?: string | null;
  pages?: number | null;
  round?: boolean;
  lat?: number;
  lng?: number;
  address?: string | null;
  question?: string | null;
  answers?: { text: string }[];
}

export interface Message {
  id: string;
  from: string;
  from_id: string;
  mine: boolean;
  text: string;
  at: number;
  media: Media | null;
  quote: { id: string; from: string; mine: boolean; text: string; kind: Media["kind"] | null } | null;
  reactions: { emoji: string; mine: boolean }[];
  state: Tick | null;
  forwarded: boolean;
  edited: boolean;
  deleted: boolean;
}

/** A tiny store that React components can subscribe to. */
function store<T>(initial: T) {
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

interface Updated {
  chats: string[];
  all?: boolean;
}

/** Runs `then` when the client says these chats changed. */
function useUpdated(then: (updated: Updated) => void) {
  useNotice<Updated>("whatsapp", "updated", then);
}

export function useNativeChats(): NativeChat[] | undefined {
  const [chats, setChats] = useState<NativeChat[]>();
  const reload = useCallback(() => void call<{ chats: NativeChat[] }>("whatsapp", "list").then(({ chats }) => setChats(chats), () => {}), []);
  useEffect(reload, [reload]);
  useUpdated(reload);
  useNotice("whatsapp", "client", reload);
  return chats;
}

/** A chat's messages, newest last, with a way to fetch older ones. */
export function useMessages(chat: string) {
  const [messages, setMessages] = useState<Message[]>();
  const [more, setMore] = useState(true);
  const reload = useCallback(() => {
    void call<Message[]>("whatsapp", "messages", { chat }).then((newest) => {
      setMessages((shown) => {
        const first = newest[0];
        if (!shown || !first) return newest;
        // Older pages fetched before stay in front of the newest one.
        const at = shown.findIndex(({ id }) => id === first.id);
        const fresh = new Set(newest.map(({ id }) => id));
        const before = at >= 0 ? shown.slice(0, at) : shown.filter((message) => message.at <= first.at && !fresh.has(message.id));
        return [...before, ...newest];
      });
    }, () => {});
  }, [chat]);
  useEffect(() => {
    setMessages(undefined);
    setMore(true);
    reload();
  }, [reload]);
  useUpdated((updated) => (updated.all || updated.chats.includes(chat)) && reload());
  const loadOlder = useCallback(async () => {
    const first = messages?.[0];
    if (!first || !more) return;
    const page = await call<Message[]>("whatsapp", "messages", { chat, before: first.id });
    if (page.length === 0) return setMore(false);
    setMessages((shown) => [...page, ...(shown ?? [])]);
  }, [chat, messages, more]);
  return { messages, loadOlder, more };
}

/** Who is typing in a chat now, as WhatsApp says. */
export function useTyping(chat: string): "typing" | "recording" | null {
  const [typing, setTyping] = useState<"typing" | "recording" | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useNotice<{ chat: string; state: string }>("whatsapp", "typing", (said) => {
    if (said.chat !== chat) return;
    clearTimeout(timer.current);
    if (said.state === "typing" || said.state === "recording") {
      setTyping(said.state);
      // WhatsApp says it again every few seconds while it goes on.
      timer.current = setTimeout(() => setTyping(null), 6_000);
    } else setTyping(null);
  });
  useEffect(() => () => clearTimeout(timer.current), []);
  useEffect(() => setTyping(null), [chat]);
  return typing;
}

/** The chat the page should open, as asked from elsewhere: the home tile, or a notification. */
const wanted = store<string | null>(null);

export function wantChat(chat: string) {
  wanted.set(chat);
}

export function useWantedChat(): [string | null, () => void] {
  return [useSyncExternalStore(wanted.subscribe, wanted.get), () => wanted.set(null)];
}

/** Each picture's version, which changes when WhatsApp says it changed. */
const versions = store<Record<string, number>>({});

export function usePictureVersions() {
  useNotice<{ id: string }>("whatsapp", "picture", ({ id }) => versions.set({ ...versions.get(), [id]: (versions.get()[id] ?? 0) + 1 }));
  return useSyncExternalStore(versions.subscribe, versions.get);
}

export const pictureOf = (id: string, version = 0) => media.url("whatsapp", "picture", { id, v: version });

export const fileOf = (chat: string, id: string) => media.url("whatsapp", "file", { chat, id });

/** What a message carries, in words. */
export function carried(kind: Media["kind"] | null | undefined, name?: string | null): string {
  switch (kind) {
    case "image":
      return "Photo";
    case "video":
      return "Video";
    case "gif":
      return "GIF";
    case "voice":
      return "Voice message";
    case "audio":
      return "Audio";
    case "sticker":
      return "Sticker";
    case "location":
      return "Location";
    case "contact":
      return "Contact";
    case "poll":
      return "Poll";
    case "document":
      return name || "Document";
    default:
      return "";
  }
}

export const NOT_AFFILIATED = "Orither is not affiliated with WhatsApp.";
export const RISK =
  "WhatsApp's terms name unofficial apps among the things that can get an account banned, and Orither's own client is one. Choosing it is at your own risk.";
