/** Up to when each of a phone's conversations was read on this computer, by the conversation's id. */
export type ReadHere = Record<string, number>;

const KEPT = 200;

/** With a conversation read up to its text of `until`. The ones read longest ago are forgotten: the phone knows of them. */
export function readUpTo(here: ReadHere, id: number | string, until: number): ReadHere {
  const all = Object.entries({ ...here, [id]: Math.max(until, here[id] ?? 0) });
  return Object.fromEntries(all.sort(([, one], [, other]) => other - one).slice(0, KEPT));
}

/** Whether the newest text in it was read here, whatever the phone says of it. */
export const isRead = (here: ReadHere, { id, date }: { id: number | string; date: number }) => (here[id] ?? 0) >= date;
