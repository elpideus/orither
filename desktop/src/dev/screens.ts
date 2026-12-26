// Phones that want to see this computer's screens, as on Windows. Without ?screens the computer does
// not answer for them, as on Linux. ?screens=ask opens a question, =watched and =allowed what follows it.

import { emit } from "@tauri-apps/api/event";

const params = new URLSearchParams(location.search);
const wanted = params.get("screens");
const names: Record<string, string> = { poco: "POCO F7", work: "Galaxy A55", long: "Alessandra's very long phone name from Ostuni (work)" };
const phone = (peer: string) => ({ peer, name: names[peer] ?? peer });
type List = ReturnType<typeof phone>[];

let state = { asking: [] as List, watching: [] as List, allowed: [] as List };
const without = (list: List, peer: unknown) => list.filter((one) => one.peer !== peer);
const change = (next: Partial<typeof state>) => {
  state = { ...state, ...next };
  void emit("notice", { feature: "screens", method: "changed", body: state, peer: null });
  return null;
};

export function screens(method: string, body: Record<string, unknown>) {
  if (wanted === null) throw "The phone is not connected";
  if (method === "answer") {
    const peer = body.peer as string;
    if (!state.asking.some((one) => one.peer === peer)) return null;
    const yes = body.answer !== "deny";
    return change({
      asking: without(state.asking, peer),
      watching: yes ? [...state.watching, phone(peer)] : state.watching,
      allowed: body.answer === "always" ? [...state.allowed, phone(peer)] : state.allowed,
    });
  }
  if (method === "forget") return change({ allowed: without(state.allowed, body.peer) });
  if (method === "stop") return change({ watching: [], allowed: state.allowed.filter(({ peer }) => !state.watching.some((one) => one.peer === peer)) });
  return state;
}

/** Another phone asks; the newest comes first, as the computer keeps them in no order. Nobody answers within `seconds`. */
export const wantsScreens = (peer = "poco", seconds = 120) => {
  change({ asking: [phone(peer), ...without(state.asking, peer)] });
  setTimeout(() => change({ asking: without(state.asking, peer) }), seconds * 1000);
};

if (wanted === "ask") setTimeout(wantsScreens, 600);
if (wanted === "watched") state.watching = [phone("poco")];
if (wanted === "allowed") state.allowed = [phone("poco")];
