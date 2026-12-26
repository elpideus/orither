import { counted, type Uses } from "./frecency";
import { setting, remember, useSetting } from "./settings";

const NONE: Uses = {};

/** Counts a use, under a name of its own for each kind of thing. */
export function use(kind: string, id: string) {
  remember(`used.${kind}`, counted(setting(`used.${kind}`, NONE), id, Date.now()));
}

export function useUses(kind: string): Uses {
  return useSetting(`used.${kind}`, NONE)[0];
}
