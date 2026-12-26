import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";

import type { Looks } from "../features/devices/look";
import { ask } from "./ask";
import { handOver } from "./settings";
import { store, useStore } from "./store";

export type Route = "cable" | "local" | "nearby" | "internet" | "relay";

export interface PeerStatus {
  id: string;
  /** Under the name it has here, which is the phone's own until the person gives it another. */
  device: { name: string; kind: "phone" | "desktop" };
  paired_at: number;
  online: boolean;
  route: Route | null;
  /** What it is and looks like. */
  looks: Looks;
}

const ROUTE_WORDS: Record<Route, string> = {
  cable: "USB cable",
  local: "Same Wi-Fi",
  nearby: "Bluetooth",
  internet: "Internet",
  relay: "Internet",
};

/** How a phone is reached now, in words. */
export function routeWords(phone: PeerStatus): string {
  if (!phone.online) return "Not connected";
  return phone.route ? ROUTE_WORDS[phone.route] : "Connecting";
}

/** What the link knows about this computer's connection, or about the way to one phone. */
export interface Diagnosis {
  reason: string;
  /** Whether it works, whatever else there is to say. */
  ok: boolean;
  title: string;
  advice: string | null;
}

const peers = store<PeerStatus[] | null>(null);
/** The phone in focus, which the computer keeps: one of those linked, as long as there are any. Undefined until it says which. */
const chosen = store<string | null | undefined>(undefined);

/** Asks which phones are linked, and which is in focus, until there is an answer, as the window shows nothing without one. */
async function askForPhones() {
  for (;;) {
    try {
      const [all, id] = await Promise.all([invoke<PeerStatus[]>("peers"), invoke<string | null>("selected")]);
      // A change that was told meanwhile is newer.
      if (chosen.get() === undefined) chosen.set(id);
      if (peers.get() === null) peers.set(all);
      return;
    } catch (error) {
      console.error("asking for the phones", error);
      await new Promise((again) => setTimeout(again, 250));
    }
  }
}

let known: Promise<void> | undefined;

/** Follows the list of phones. Resolves once there is one, and with it something to show. */
export function phonesKnown(): Promise<void> {
  if (known) return known;
  known = askForPhones();
  // A phone that was set up anew keeps what was chosen for it. The computer tells that before the list
  // without its old link, and once more here, in case nobody listened when it happened.
  const handAllOver = (all: [string, string][]) => all.forEach(([from, to]) => handOver(from, to));
  void listen<[string, string][]>("replaced", (event) => handAllOver(event.payload));
  void call<[string, string][]>("setup", "replaced").then(handAllOver, () => {});
  // A list like the one shown changes nothing, and would draw every phone's parts again.
  let last = "";
  void listen<PeerStatus[]>("peers", (event) => {
    const now = JSON.stringify(event.payload);
    if (now === last) return;
    last = now;
    peers.set(event.payload);
  });
  // Also when it was not this window that put another in focus: an AI tool can, and unlinking the one that was does.
  void listen<string | null>("selected", (event) => chosen.set(event.payload));
  return known;
}

/**
 * Calls a feature, on this computer if it lives here and on a phone if not:
 * the phone `peer` names, or else the one in focus.
 */
export function call<T = unknown>(feature: string, method: string, body: object = {}, peer?: string): Promise<T> {
  return invoke<T>("call", { feature, method, body, peer: peer ?? null });
}

/** Asks what stands in the way of being reached, or of reaching `peer`. It answers within three seconds. */
export function diagnose(peer?: string): Promise<Diagnosis> {
  return call("link", "diagnose", peer ? { peer } : {});
}

/** How often it is looked whether Orither is still on a phone that is not connected, while that is on the screen. */
const LOOK_AGAIN = 5_000;

/** Whether the phone is on the cable and Orither is not on it any more. Without the cable that is not known, and this is false. */
export function useRemoved(phone: PeerStatus | null | undefined): boolean {
  const [removed, setRemoved] = useState<string>();
  const id = phone && !phone.online ? phone.id : undefined;
  useEffect(() => {
    if (!id) return;
    let shown = true;
    const look = () => {
      if (document.hidden) return;
      call<boolean>("setup", "gone", { peer: id }).then((gone) => shown && setRemoved(gone ? id : undefined), () => {});
    };
    look();
    const again = setInterval(look, LOOK_AGAIN);
    return () => {
      shown = false;
      clearInterval(again);
    };
  }, [id]);
  return id !== undefined && removed === id;
}

export function unpair(id: string): Promise<void> {
  return invoke("unpair", { id });
}

/** What there is to say of a clean start: whether WhatsApp may still list Orither's own client. */
export type Afresh = { account: "none" | "signed-out" | "listed" | null };

/** Why no phone is linked, if this computer had an older Orither and none was linked since. */
export function startedAfresh(): Promise<Afresh | null> {
  return invoke<Afresh | null>("started_afresh").catch(() => null);
}

/** Puts a phone in focus. Everything that shows one phone's things follows it. Ends once the computer's side does too. */
export async function select(id: string): Promise<void> {
  await invoke("select", { id });
  chosen.set(id);
}

/** Every paired device, or null until they have loaded. */
export function usePeers(): PeerStatus[] | null {
  void phonesKnown();
  return useStore(peers);
}

/** The phone in focus, connected or not. */
export function usePhone(): PeerStatus | null {
  const all = usePeers() ?? [];
  const id = useStore(chosen);
  return all.find((peer) => peer.id === id) ?? null;
}

/** What a linked phone is called, for code outside React. */
export const peerName = (id: string) => peers.get()?.find((peer) => peer.id === id)?.device.name;

/**
 * The id of the phone in focus, for code outside React. What takes more than one step asks for it once, as
 * it begins, and names it in each: the person may put another in focus meanwhile.
 */
export const focusedId = (): string | undefined => chosen.get() ?? undefined;

interface Notice {
  feature: string;
  method: string;
  body: unknown;
  /** The phone it came from, or is about. */
  peer: string | null;
}

const noticeListeners = new Set<(notice: Notice) => void>();
let hearing: Promise<unknown> | undefined;

/** Resolves once notices arrive, for whoever asks how things are and must not miss what changes next. */
export function hearNotices(): Promise<unknown> {
  hearing ??= listen<Notice>("notice", (event) => noticeListeners.forEach((notify) => notify(event.payload)));
  return hearing;
}

function watchNotices(handler: (notice: Notice) => void) {
  noticeListeners.add(handler);
  void hearNotices();
  return () => void noticeListeners.delete(handler);
}

/**
 * Runs `handler` for each such message. By default only messages about the phone
 * in focus, or about no phone in particular, arrive; `everyPhone` takes all.
 */
export function useNotice<T>(
  feature: string,
  method: string,
  handler: (body: T, peer: string | null) => void,
  { everyPhone = false } = {},
) {
  const latest = useRef(handler);
  latest.current = handler;
  useEffect(
    () =>
      watchNotices((notice) => {
        if (notice.feature !== feature || notice.method !== method) return;
        if (!everyPhone && notice.peer !== null && notice.peer !== focusedId()) return;
        latest.current(notice.body as T, notice.peer);
      }),
    [feature, method, everyPhone],
  );
}

export interface Remote<T> {
  data: T | undefined;
  error: string | undefined;
  loading: boolean;
  /** When the data came, in milliseconds. */
  at: number | undefined;
  /** The phone is not connected, so the data is from when it last was. */
  away: boolean;
  reload: () => void;
}

/** The latest answers, so a page shows what it had at once when it is opened again, or its phone is away. */
const answers = new Map<string, { data: unknown; at: number }>();
const ANSWERS_KEPT = 80;

function keep(id: string, data: unknown) {
  answers.delete(id);
  answers.set(id, { data, at: Date.now() });
  if (answers.size > ANSWERS_KEPT) answers.delete(answers.keys().next().value!);
}

/** Forgets them, so that a page that could not show one is not given it again. */
export const forgetAnswers = () => answers.clear();

interface Asked<T> {
  id: string;
  data: T | undefined;
  at: number | undefined;
  error: string | undefined;
  loading: boolean;
}

function start<T>(id: string): Asked<T> {
  const kept = answers.get(id) as { data: T; at: number } | undefined;
  return { id, data: kept?.data, at: kept?.at, error: undefined, loading: true };
}

const refreshes = new Set<() => void>();

/** Asks again for everything the window shows. */
export const refresh = () => refreshes.forEach((again) => again());

function useAnswer<T>(feature: string, method: string, body: object, target: string | undefined, ready: boolean): Remote<T> {
  const key = JSON.stringify(body);
  const id = `${target}/${feature}.${method}${key}`;
  const [state, setState] = useState<Asked<T>>(() => start(id));
  const request = useRef(0);

  const reload = useCallback(() => {
    const current = ++request.current;
    const now = (state: Asked<T>) => (state.id === id ? state : start<T>(id));
    setState((state) => ({ ...now(state), loading: true }));
    ask(() => call<T>(feature, method, JSON.parse(key), target)).then(
      (data) => {
        keep(id, data);
        if (current === request.current) setState({ id, data, at: Date.now(), error: undefined, loading: false });
      },
      (error: unknown) => current === request.current && setState((state) => ({ ...now(state), error: String(error), loading: false })),
    );
  }, [feature, method, key, target, id]);

  useEffect(() => {
    if (!ready) return;
    reload();
    refreshes.add(reload);
    return () => void refreshes.delete(reload);
  }, [ready, reload]);

  // Another phone's answer is not this one's, so it is not shown while the new one loads.
  const { data, at, error, loading } = state.id === id ? state : start<T>(id);
  return { data, at, error, loading, away: !ready, reload };
}

/**
 * Keeps a value from the phone in focus (or from `peer`), fetched again whenever
 * that phone comes back or another one takes focus.
 */
export function useCall<T>(feature: string, method: string, body: object = {}, peer?: string): Remote<T> {
  const focused = usePhone();
  const all = usePeers() ?? [];
  const target = peer ?? focused?.id;
  const online = all.find((candidate) => candidate.id === target)?.online ?? false;
  const answer = useAnswer<T>(feature, method, body, target, online);
  // One that is back before it was missed, as after a quick restart, never went offline here.
  useNotice("link", "connected", (_, from) => void (online && from === target && answer.reload()), { everyPhone: true });
  return answer;
}

/** Keeps a value this computer answers itself, whether or not a phone is connected. */
export function useHere<T>(feature: string, method: string, body: object = {}, peer?: string): Remote<T> {
  const focused = usePhone();
  return useAnswer(feature, method, body, peer ?? focused?.id, true);
}

/** How long the phone gets to write down what the person did in a notification's app, once that notification is gone. */
const WRITTEN_WITHIN = 1500;

/** Asks anew when a notification goes from the phone: its app was opened there, and what it held was read. */
export function useAgainOnceRead({ away, reload }: Pick<Remote<unknown>, "away" | "reload">) {
  const [gone, setGone] = useState(0);
  useNotice("notifications", "removed", () => setGone((times) => times + 1));
  useEffect(() => {
    if (gone === 0 || away) return;
    const timer = setTimeout(reload, WRITTEN_WITHIN);
    return () => clearTimeout(timer);
  }, [gone, away, reload]);
}

/** Asks anew when the window comes back to the front, for what changes elsewhere without a word. */
export function useAgainInFront({ away, reload }: Pick<Remote<unknown>, "away" | "reload">) {
  useEffect(() => {
    if (away) return;
    window.addEventListener("focus", reload);
    return () => window.removeEventListener("focus", reload);
  }, [away, reload]);
}

export const media = {
  /** Where the app serves bytes from a phone, for `<img>` and the like. */
  url(feature: string, method: string, body: object, peer = focusedId()): string {
    const origin = navigator.userAgent.includes("Windows") ? "http://orither.localhost" : "orither://localhost";
    const phone = peer ? `&p=${encodeURIComponent(peer)}` : "";
    return `${origin}/${feature}/${method}?b=${encodeURIComponent(JSON.stringify(body))}${phone}`;
  },
};
