import type { Access } from "./access";

/**
 * The phone says `extended` of whatever waits for its helper, and `restarts` says what keeps the
 * helper from starting by itself. On a phone that was set up that is its Developer options, its Wi-Fi,
 * or nothing, and then the helper is about to run: each thing says that in place of `extended`, which
 * stays with the phones that need the cable.
 */
export function withReasons(items: Access[]): Access[] {
  const restarts = items.find(({ id }) => id === "restarts");
  if (!restarts || restarts.state === "never" || ["extended", "turned-off"].some((what) => restarts.missing.includes(what))) return items;
  const reason = ["developer-options", "network", "wifi"].find((what) => restarts.missing.includes(what)) ?? "starting";
  return items.map((item) => (item.missing.includes("extended") ? { ...item, missing: item.missing.map((what) => (what === "extended" ? reason : what)) } : item));
}

/** It comes by itself, so there is nothing to press. */
export const comesByItself = ({ missing }: Pick<Access, "missing">) => ["wifi", "starting"].some((what) => missing.includes(what));

/** The helper waits for the person, at the phone: a cable would not help. */
export const waitsAtPhone = ({ missing }: Pick<Access, "missing">) => ["developer-options", "network"].some((what) => missing.includes(what));

/** What the phone is asked for to turn `access` on: what keeps its helper from starting goes by the name of restarts. */
export const askedAs = (access: Pick<Access, "id" | "missing">) => (waitsAtPhone(access) ? "restarts" : access.id);

/** The first thing that waits for the phone's helper, and so says what to do about it. */
export const waitsForHelper = (items: Access[]) => items.find(({ missing }) => ["extended", "developer-options", "network", "wifi", "starting"].some((what) => missing.includes(what)));

/** Whether plugging the phone into this computer, once, turns it on. */
export const wantsCable = ({ missing }: Pick<Access, "missing">) => ["extended", "xiaomi-security", "full-app"].some((what) => missing.includes(what));

const asksByName = (what: string) => what.startsWith("permission:");

/** What the person does once on the phone: a switch, whatever it turns on, or the questions Android asks one by one. */
export interface Switch {
  id: string;
  items: Access[];
  by: "switch" | "questions";
}

/** What is off, by the switch on the phone that covers it, in the order it came. */
export function bySwitch(items: Access[]): Switch[] {
  const groups = Map.groupBy(items, (item) => item.missing.filter((what) => !asksByName(what)).join(" ") || "questions");
  return [...groups].map(([id, items]) => ({ id, items, by: id === "questions" ? id : "switch" }));
}

/** What to ask the phone for, one after another: each switch once, and each question. */
export function inTurn(items: Access[]): Access[][] {
  return bySwitch(items).flatMap(({ by, items }) => (by === "switch" ? [items] : items.map((item) => [item])));
}
