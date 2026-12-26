import { useSyncExternalStore } from "react";

import type { Shown } from "../viewer/kind";

/** What the person drags out of a page. */
export interface Carried {
  /** The one that is under the pointer. */
  first: { name: string; picture?: string; folder: boolean };
  /** The files among them. Folders stay on the phone. */
  files: Shown[];
  /** Where all of them are on the phone, if they can be moved there. */
  paths: string[];
  /** How many there are. */
  count: number;
}

/** What is under the pointer while it is dragged. */
export type Ghost = Carried["first"] & {
  count: number;
  /** How far it is, and what to do. */
  says?: string;
  /** From 0 to 1, while it is fetched. */
  part?: number;
};

/** Where it would go now. */
export interface Target {
  /** The place itself, which gets a frame. */
  box: { left: number; top: number; width: number; height: number };
  says: string;
  /** It cannot go there now. */
  not: boolean;
}

interface Look {
  ghost?: Ghost;
  target?: Target;
}

let look: Look = {};
const listeners = new Set<() => void>();

export function show(change: Look) {
  look = { ...look, ...change };
  listeners.forEach((notify) => notify());
}

const subscribe = (notify: () => void) => {
  listeners.add(notify);
  return () => void listeners.delete(notify);
};

export const useLook = () => useSyncExternalStore(subscribe, () => look);
