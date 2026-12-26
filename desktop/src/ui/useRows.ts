import { type FocusEvent, type KeyboardEvent, useState } from "react";

import { moveFocus } from "./Menu";

const ROW = "data-row";

/** The row of a list made with `useRows`. */
export const rowOf = (list: Element | null | undefined, id: string) => list?.querySelector<HTMLElement>(`[${ROW}="${CSS.escape(id)}"]`);

/**
 * A list of rows is one stop for Tab, however long it is: the row the keyboard was on last, or the open
 * one, or the first. The arrows, Home and End lead from there, and open nothing on their way.
 */
export function useRows(ids: string[], open?: string | null) {
  const [last, setLast] = useState<string>();
  const stop = [last, open].find((id) => id && ids.includes(id)) ?? ids[0];
  return {
    list: {
      onKeyDown: (event: KeyboardEvent<HTMLElement>) => void moveFocus(event, { next: ["ArrowDown"], back: ["ArrowUp"] }, `[${ROW}]`),
      onFocus: ({ target }: FocusEvent) => setLast(target.getAttribute(ROW) ?? last),
    },
    /** What makes a button one of the rows. */
    row: (id: string) => ({ [ROW]: id, tabIndex: id === stop ? 0 : -1 }),
  };
}
