import { Smartphone } from "lucide-react";
import { useEffect, useMemo, useSyncExternalStore } from "react";

import { announce } from "../../core/island";
import { call, focusedId, useAgainInFront, useCall, usePeers, useNotice } from "../../core/link";
import { setting, useSetting } from "../../core/settings";

/** A call on a phone, cellular or through an app such as WhatsApp. */
export interface Call {
  id: string;
  source: "cellular" | "app";
  app: string;
  appLabel: string;
  name: string;
  number: string | null;
  picture: boolean;
  video: boolean;
  state: "ringing" | "dialing" | "active" | "held" | "ended";
  since: number;
  can: { answer: boolean; decline: boolean; hangup: boolean };
}

/** A call, with the phone it is on. */
export interface PhoneCall {
  peer: string;
  call: Call;
}

/** Where a phone's call audio is heard, from the computer's side. */
export interface Audio {
  /** How Bluetooth stands, which carries calls when the link cannot. */
  state: "unsupported" | "no-bluetooth" | "unknown-phone" | "unpaired" | "pairing" | "disconnected" | "connecting" | "connected";
  /** `another`: at another computer the phone is linked with. */
  where: "computer" | "phone" | "another";
  /** Where the person talks in the calls they answer or dial here. */
  prefers: "computer" | "phone";
  /** Whether a call can sound here at all. */
  here: boolean;
  /**
   * `failed`: this call's sound should have come here and did not. `another`: the person has it at
   * another computer.
   */
  why?: "computer" | "microphone" | "helper" | "slow-link" | "failed" | "another" | null;
  detail: string | null;
}

/** How long a word about a call's sound stays on screen. */
const SAID_LASTS = 10_000;

/** Says where a call's sound is, when it is not here. The call itself goes on. */
function talkOnPhone(title: string, detail?: string) {
  announce({ id: "call-sound", icon: Smartphone, title, detail, lasts: SAID_LASTS });
}

/** Before a call is answered or dialled here: brings its sound where the person talks then, and says whether that is here. */
const talk = (peer: string | undefined) => call<boolean>("calls", "talk", { peer }).catch(() => false);

/** Where a phone's calls sound, and whether they can sound here. Null where the phone does not say, and undefined until it does. */
export function useCallSound(peer: string | undefined) {
  const audio = useCall<Audio>("calls", "audio", { peer }, peer);
  useNotice("calls", "audio", audio.reload, { everyPhone: true });
  // A microphone may have been plugged in or allowed meanwhile.
  useAgainInFront(audio);
  // What the phone allows decides whether it can hand the sound over.
  useNotice("access", "changed", audio.reload, { everyPhone: true });
  if (!audio.data) return audio.loading && !audio.away ? undefined : null;
  const move = (to: "computer" | "phone") =>
    void call("calls", "route", { to, peer })
      .catch((reason: unknown) => talkOnPhone(to === "computer" ? "The call's sound is on your phone" : "The call's sound did not move", String(reason)))
      .finally(audio.reload);
  const prefer = (to: "computer" | "phone") => void call("calls", "prefer", { to, peer }).catch(() => {}).finally(audio.reload);
  const pair = () => void call("calls", "pair", { peer }).catch(() => {}).finally(audio.reload);
  return { ...audio.data, can: audio.data.here, move, prefer, pair };
}

let byPhone: Record<string, Call[]> = {};
let flat: PhoneCall[] = [];
const listeners = new Set<() => void>();

function put(peer: string, calls: Call[]) {
  byPhone = { ...byPhone, [peer]: calls };
  flat = Object.entries(byPhone).flatMap(([phone, list]) => list.map((entry) => ({ peer: phone, call: entry })));
  listeners.forEach((notify) => notify());
}

function subscribe(notify: () => void) {
  listeners.add(notify);
  return () => void listeners.delete(notify);
}

/** Keeps every connected phone's calls, and says when a sound did not come; mounted once, by the calls feature. */
export function useFollowCalls() {
  const peers = usePeers() ?? [];
  const online = peers.filter((peer) => peer.online).map((peer) => peer.id);
  const key = online.join(",");
  useEffect(() => {
    for (const peer of Object.keys(byPhone)) if (!online.includes(peer)) put(peer, []);
    for (const peer of online) {
      call<{ calls: Call[] }>("calls", "list", {}, peer).then(
        ({ calls }) => put(peer, calls ?? []),
        () => put(peer, []),
      );
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  useNotice<{ calls: Call[] }>("calls", "changed", ({ calls }, peer) => peer && put(peer, calls ?? []), { everyPhone: true });
  useNotice<{ error: string }>("calls", "failed", ({ error }) => talkOnPhone("The call's sound is on your phone", error.replace(/^Call sound: /, "")), { everyPhone: true });
}

/** Every call on every phone, ringing ones first. */
export function useCalls(): PhoneCall[] {
  const all = useSyncExternalStore(subscribe, () => flat);
  return useMemo(() => [...all].sort((a, b) => Number(b.call.state === "ringing") - Number(a.call.state === "ringing") || b.call.since - a.call.since), [all]);
}

/** The phones with a call ringing, for the ripple around their mark. */
export function useRingingPhones(): string[] {
  const all = useSyncExternalStore(subscribe, () => flat);
  return useMemo(() => [...new Set(all.filter(({ call }) => call.state === "ringing").map(({ peer }) => peer))], [all]);
}

/** Answers, declines or ends a call. */
export async function act({ call: { id }, peer }: PhoneCall, action: "answer" | "decline" | "hangup") {
  if (action === "answer") await talk(peer);
  await call("calls", action, { id }, peer);
}

export function describe({ call: entry }: PhoneCall): string {
  const kind = entry.video ? "video call" : "call";
  const via = entry.source === "cellular" ? (entry.video ? "Video call" : "Phone call") : `${entry.appLabel} ${kind}`;
  switch (entry.state) {
    case "ringing":
      return `${via}, ringing`;
    case "dialing":
      return `${via}, calling…`;
    case "held":
      return `${via}, on hold`;
    case "ended":
      return "Call ended";
    default:
      return via;
  }
}

/** A SIM a phone call can go out on. */
export interface Sim {
  id: string;
  label: string;
}

export interface Sims {
  sims: Sim[];
  /** The SIM Android uses by itself, when one is set. */
  preferred: string | null;
  /** The phone's, as "IT", in which its numbers without a country's code are. A phone from before says none. */
  country?: string | null;
}

/** The phone's SIMs, and the one calls from here go out on: the one picked here, else Android's, else the first. */
export function useSims(): { sims: Sim[]; sim: string | undefined; pick: (id: string) => void } {
  const phone = focusedId();
  const listed = useCall<Sims>("calls", "sims");
  const [picked, pick] = useSetting<string | null>(`calls.sim.${phone}`, null);
  // As they were, until the phone says them again: with two of them there is a choice over the button that calls.
  const [kept, keep] = useSetting<Sims | null>(`calls.sims.${phone}`, null);
  const { data } = listed;
  useEffect(() => {
    if (data && JSON.stringify(data) !== JSON.stringify(kept)) keep(data);
  }, [data, kept, keep]);
  const known = data ?? kept;
  const sims = known?.sims ?? [];
  const sim = sims.find(({ id }) => id === picked)?.id ?? known?.preferred ?? sims[0]?.id;
  return { sims, sim, pick };
}

/** Calls somebody through an app of the phone in focus, by the contact's entry for it. */
export async function placeCall(data: string) {
  const phone = focusedId();
  await talk(phone);
  await call("calls", "place", { data }, phone);
}

/** Calls a number from the phone in focus. */
export async function dialNumber(number: string, sim?: string) {
  const phone = focusedId();
  const chosen = sim ?? setting<string | null>(`calls.sim.${phone}`, null) ?? undefined;
  const here = await talk(phone);
  await call("calls", "dial", chosen ? { number, sim: chosen } : { number }, phone);
  if (!here) talkOnPhone("Calling", "Talk on your phone.");
}
