import { useEffect } from "react";

import { call, useNotice } from "../../core/link";
import { store, useStore } from "../../core/store";
import type { Phone } from "./turn";

const SCREENS = "screens";

/** The phones that want to see this computer's screens, see them now, and may without asking. */
interface Screens {
  asking: Phone[];
  watching: Phone[];
  allowed: Phone[];
}

/** Nothing where the desktop asks by itself, as on Linux: the computer does not answer for it there. */
const NONE: Screens = { asking: [], watching: [], allowed: [] };
const screens = store(NONE);

export const useScreens = () => useStore(screens);

const load = () => void call<Screens>(SCREENS, "state").then(screens.set, () => {});

/** Keeps [useScreens] true; mounted once. */
export function useFollowScreens() {
  useEffect(load, []);
  useNotice<Screens>(SCREENS, "changed", screens.set, { everyPhone: true });
}

/** Answers a phone's question, which is over for this window at once. */
export function answer(peer: string, reply: "once" | "always" | "deny") {
  const now = screens.get();
  screens.set({ ...now, asking: now.asking.filter((phone) => phone.peer !== peer) });
  call(SCREENS, "answer", { peer, answer: reply }).catch(load);
}

/** Takes back that a phone may without asking. */
export const askAgain = (peer: string) => void call(SCREENS, "forget", { peer }).catch(load);

/** Ends it for every phone. Those that might without asking are asked about again. */
export const stop = () => void call(SCREENS, "stop").catch(load);
