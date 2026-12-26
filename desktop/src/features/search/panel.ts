import { store } from "../../core/store";

/** Whether the search panel is open. */
export const panel = store(false);

/** Home's own search field, while Home shows. */
export const homeField: { current: HTMLInputElement | null } = { current: null };

/** Goes to the search: Home's field if it is there, else a panel over the page. */
export function openSearch() {
  if (homeField.current) homeField.current.focus();
  else panel.set(true);
}
