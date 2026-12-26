import { ClipboardPaste, Copy, ExternalLink, Scissors, TextSelect } from "lucide-react";
import { invoke } from "@tauri-apps/api/core";

import { call } from "../core/link";
import { type Entry, openMenu } from "./Menu";
import { rightClickByKey, writesIn } from "./rightClick";

const copy = (text: string) => void call("clipboard", "copy", { text });

type Field = HTMLInputElement | HTMLTextAreaElement;

const isField = (target: HTMLElement): target is Field => "selectionStart" in target;

/** The words selected in what one writes in. */
const selectedIn = (field: HTMLElement) => (isField(field) ? field.value.slice(field.selectionStart ?? 0, field.selectionEnd ?? 0) : String(getSelection()));

/** Pastes as the keys do: what the field makes of files or long text comes first, and Undo takes it back. */
async function paste(into: HTMLElement) {
  const text = await call<string | null>("clipboard", "text");
  into.focus();
  const clipboardData = new DataTransfer();
  if (text) clipboardData.setData("text/plain", text);
  const untaken = into.dispatchEvent(new ClipboardEvent("paste", { clipboardData, bubbles: true, cancelable: true }));
  if (untaken && text) document.execCommand("insertText", false, text);
}

/** What one can do in a field. */
export function fieldEntries(field: HTMLElement): Entry[] {
  const fixed = isField(field) && (field.readOnly || field.disabled);
  const words = selectedIn(field);
  const empty = isField(field) ? field.value === "" : field.textContent === "";
  const cut = () => {
    copy(words);
    field.focus();
    document.execCommand("delete");
  };
  const all = () => {
    field.focus();
    if (isField(field)) field.select();
    else getSelection()?.selectAllChildren(field);
  };
  return [
    !fixed && { icon: Scissors, label: "Cut", keys: "Ctrl+X", disabled: words === "", run: cut },
    { icon: Copy, label: "Copy", keys: "Ctrl+C", disabled: words === "", run: () => copy(words) },
    !fixed && { icon: ClipboardPaste, label: "Paste", keys: "Ctrl+V", run: () => void paste(field) },
    "line",
    { icon: TextSelect, label: "Select all", keys: "Ctrl+A", disabled: empty, run: all },
  ];
}

/** What one can do with a web address. */
export const linkEntries = (address: string): Entry[] => [
  { icon: ExternalLink, label: "Open link", run: () => void invoke("plugin:opener|open_url", { url: address }) },
  { icon: Copy, label: "Copy link", run: () => copy(address) },
];

/** The words of the paragraph, bubble or line that was clicked, where the page lets one select them. */
function wordsOf(target: Element): string {
  let words = "";
  for (let node: HTMLElement | null = target as HTMLElement; node && getComputedStyle(node).webkitUserSelect === "text"; node = node.parentElement) words = node.innerText;
  return words.trim();
}

let empty = (): Entry[] => [];

/** What the menu of an empty place has: the way back, and Refresh. The window's frame says so once. */
export const setPlaceEntries = (entries: () => Entry[]) => void (empty = entries);

/** The same, for a page whose empty places have more to offer. */
export const placeEntries = (): Entry[] => empty();

/**
 * A right click always opens Orither's own menu, and never the browser's: that of what was clicked
 * (`menuOf`), or else one for the field, the words or the empty place that is there.
 */
export function catchRightClicks() {
  rightClickByKey();
  window.addEventListener("contextmenu", (event) => {
    if (event.defaultPrevented) return;
    const target = event.target as HTMLElement;
    const field = target.closest<HTMLElement>("input, textarea, [contenteditable='true']");
    if (field && writesIn(field as HTMLInputElement)) {
      field.focus();
      return openMenu(event, "Text", fieldEntries(field));
    }
    const link = target.closest<HTMLAnchorElement>("a[href]");
    if (link) return openMenu(event, "Link", linkEntries(link.getAttribute("href")!));
    const words = wordsOf(target);
    openMenu(event, "Page", words ? [{ icon: Copy, label: "Copy", run: () => copy(words) }] : placeEntries());
  });
}

const isSelectAll = ({ ctrlKey, metaKey, altKey, key }: KeyboardEvent) => (ctrlKey || metaKey) && !altKey && key.toLowerCase() === "a";

/** Ctrl+A is for a field, and for a list that takes it. Anywhere else the browser would mark every word of the window. */
export function keepSelectAllInFields() {
  const last = (event: KeyboardEvent) => {
    if (isSelectAll(event) && !writesIn(event.target as HTMLInputElement)) event.preventDefault();
  };
  // A list listens to the window too, and leaves alone what is taken already. So this comes after all others, each time anew.
  const first = (event: KeyboardEvent) => {
    window.removeEventListener("keydown", last);
    if (isSelectAll(event)) window.addEventListener("keydown", last);
  };
  window.addEventListener("keydown", first, { capture: true });
}
