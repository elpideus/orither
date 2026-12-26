import { call, media } from "../../core/link";
import type { Shown } from "./kind";

/** What the computer does with a file, in the words of `transfer.rs`. */
export const wanted = ({ source, name, size }: Shown) => ({ ...source, name, size: size ?? null });

/** How it went is told by a toast (`features/transfers`), so nobody has to listen here. */
const told = (what: Promise<unknown>) => void what.catch(() => {});

/** Saves them, all of one phone, in Downloads. */
export const download = (items: Shown[]) => told(call("transfer", "save", { files: items.map(wanted) }, items[0]?.phone));
export const openElsewhere = (item: Shown) => told(call("transfer", "open", wanted(item), item.phone));

/** Where the file itself is. */
export const itself = ({ source: { feature, method, body } }: Shown, peer?: string) => media.url(feature, method, body, peer);

/** The longest side of a picture that the phone makes of one that only it can read. */
const LARGEST_SIDE = 4096;

/** Where the phone makes a picture that any computer can show. */
export const madeShowable = ({ source: { feature, body } }: Shown, peer?: string) => media.url(feature, "picture", { ...body, size: LARGEST_SIDE }, peer);

/** Part of a file, from the byte `from` on. */
export async function part({ source: { feature, method, body } }: Shown, from: number, count: number, peer?: string): Promise<ArrayBuffer> {
  const answer = await fetch(media.url(feature, method, { ...body, from, count }, peer));
  if (!answer.ok) throw new Error("The phone did not send it");
  return answer.arrayBuffer();
}

/** What an older Orither on the phone says of what it does not know, and what this computer makes of that (`afar.rs`). */
export const isOld = (why: string) => why.includes("has no method") || why.includes("is too old");

export interface Known {
  size: number;
}

/** How the file is now. It fails with why there is none, and gives nothing if the phone is too old to say. */
export async function about({ source: { feature, body } }: Shown, peer?: string): Promise<Known | undefined> {
  try {
    return await call<Known>(feature, "about", body, peer);
  } catch (error) {
    if (isOld(String(error))) return undefined;
    throw error;
  }
}

/** Whether it is the way to the phone that broke, which says nothing of the file (`session.rs`, `features/mod.rs`). */
export const isAway = (why: string) => /connection lost|not connected|did not answer/.test(why);

/** Why something did not come, if the phone can tell: it was deleted there, or may not be read. */
export const whyNot = (item: Shown, peer?: string): Promise<string | undefined> =>
  about(item, peer).then(
    () => undefined,
    (error: unknown) => (isAway(String(error)) ? "The phone is not connected" : String(error)),
  );

/** Where a sound or a video plays from, and whether it would play with another codec in the system. */
export interface Playable {
  address: string;
  /** Whether it has to be let go of. */
  lent: boolean;
  systems: boolean;
  /** In bytes. */
  size: number;
}

export async function playable(item: Shown, peer?: string): Promise<Playable> {
  const { address, ...more } = await call<{ address: string | null; systems: boolean; size: number }>("viewer", "play", { ...item.source, mime: item.mime, peer });
  return { address: address ?? itself(item, peer), lent: address !== null, ...more };
}

/** How long ahead of where it plays the phone sends it. */
const AHEAD = 45;

/** Says how much of it is needed when `time` of all its `lasts` seconds is played, so that the phone sends no more than that. */
export function reach({ address, lent, size }: Playable, time: number, lasts: number) {
  if (lent && lasts > 0) told(call("viewer", "reach", { address, byte: Math.ceil((size * (time + AHEAD)) / lasts) }));
}

export const doneWith = ({ address, lent }: Playable) => {
  if (lent) told(call("viewer", "stop", { address }));
};
