/** A phone, as the computer names it in `screens/state`. */
export interface Phone {
  peer: string;
  name: string;
}

/** Whose question shows, one phone at a time: another one that asks meanwhile never takes its place under the pointer. */
export const inTurn = (asking: Phone[], shown?: string): Phone | undefined => asking.find(({ peer }) => peer === shown) ?? asking[0];

/** "Pixel 9", "Pixel 9 and POCO F7", "Pixel 9, POCO F7 and Galaxy A55". */
export function names(phones: Phone[]): string {
  const all = phones.map(({ name }) => name);
  return all.length > 1 ? `${all.slice(0, -1).join(", ")} and ${all.at(-1)}` : all[0];
}
