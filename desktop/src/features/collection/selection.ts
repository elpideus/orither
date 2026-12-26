/** What is selected of a list, by the ids of what is in it. */
export interface Picked {
  ids: ReadonlySet<string>;
  /** Where a stretch begins that Shift takes along. */
  from?: string;
  /** Where the keyboard is. */
  at?: string;
}

export const NONE: Picked = { ids: new Set() };

export const only = (id: string): Picked => ({ ids: new Set([id]), from: id, at: id });

/** One more, or one less. */
export function toggled({ ids }: Picked, id: string): Picked {
  const next = new Set(ids);
  if (!next.delete(id)) next.add(id);
  return { ids: next, from: id, at: id };
}

/** All from where the last one was picked up to this one, in the order of the list, instead of what was selected or as well. */
export function stretched({ ids, from, at }: Picked, order: string[], to: string, adds: boolean): Picked {
  const begins = [from, at, order[0]].find((id) => id !== undefined && order.includes(id))!;
  const [low, high] = [order.indexOf(begins), order.indexOf(to)].sort((a, b) => a - b);
  return { ids: new Set([...(adds ? ids : []), ...order.slice(low, high + 1)]), from: begins, at: to };
}

/** All of them. */
export const everything = (picked: Picked, order: string[]): Picked => ({ ...picked, ids: new Set(order) });

/** What a lasso has caught, instead of what was selected or as well. */
export const caught = ({ ids, from, at }: Picked, hits: string[], adds: boolean): Picked => ({ ids: new Set([...(adds ? ids : []), ...hits]), from: hits[0] ?? from, at: hits.at(-1) ?? at });

/** Without what is not in the list any more. The same one if all of it is. */
export function still(picked: Picked, there: ReadonlySet<string>): Picked {
  const { ids, from, at } = picked;
  const left = [...ids].filter((id) => there.has(id));
  const known = (id?: string) => (id !== undefined && there.has(id) ? id : undefined);
  if (left.length === ids.size && known(from) === from && known(at) === at) return picked;
  return { ids: new Set(left), from: known(from), at: known(at) };
}
