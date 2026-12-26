import type { Phone } from "./cable";

type Plugged = Pick<Phone, "id" | "name" | "at">;

/** What the screen remembers of the phones on cables, of which it shows one. */
export interface Kept {
  picked?: string;
  /** Those that are there, in the order they came. */
  came: string[];
}

const atWork = ({ at }: Plugged) => at === "working" || at === "paused";

/** The phone to show: the picked one, else one that is being set up, else the newest, which is the first. */
export function shown<P extends Plugged>(phones: P[], picked?: string): P | undefined {
  return phones.find(({ id }) => id === picked) ?? phones.find(atWork) ?? phones[0];
}

/**
 * Follows the phones that come and go. One that is being set up stays on the screen when another is
 * plugged in, and so does its last page, until another comes after that.
 */
export function follow(kept: Kept, phones: Plugged[]): Kept {
  const there = kept.came.filter((id) => phones.some((phone) => phone.id === id));
  // The newest is first in the list.
  const news = phones.map(({ id }) => id).filter((id) => !kept.came.includes(id)).reverse();
  const before = shown(phones, kept.picked);
  const freed = news.length > 0 && before && !atWork(before) ? undefined : kept.picked;
  const now = shown(phones, freed);
  const picked = now && atWork(now) ? now.id : freed;
  const same = picked === kept.picked && news.length === 0 && there.length === kept.came.length;
  return same ? kept : { picked, came: [...there, ...news] };
}

/** A phone's name, numbered in the order they came when another one there has the same. */
export function label(phones: Plugged[], came: string[], id: string): string {
  const name = phones.find((phone) => phone.id === id)?.name ?? "";
  const alike = came.filter((other) => phones.some((phone) => phone.id === other && phone.name === name));
  return alike.length > 1 ? `${name} ${alike.indexOf(id) + 1}` : name;
}
