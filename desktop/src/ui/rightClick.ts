import type { Point } from "./entries";

/** What of an element says whether one writes in it. */
type Written = Pick<HTMLInputElement, "tagName" | "type"> & { isContentEditable?: boolean };

/** Fields without words, where Cut and Paste mean nothing. */
const WORDLESS = new Set(["checkbox", "radio", "range", "button", "submit", "file", "color"]);

export const writesIn = ({ tagName, type, isContentEditable }: Written) => isContentEditable === true || tagName === "TEXTAREA" || (tagName === "INPUT" && !WORDLESS.has(type));

export const liesOn = ({ x, y }: Point, words: Pick<DOMRect, "left" | "right" | "top" | "bottom">[]) => words.some(({ left, right, top, bottom }) => x >= left && x <= right && y >= top && y <= bottom);

/** The words selected on the page, if that is where a point is. Those in a field are not among them. */
export function wordsAt(point: Point): string {
  const selection = getSelection();
  return selection && !selection.isCollapsed && liesOn(point, [...selection.getRangeAt(0).getClientRects()]) ? String(selection) : "";
}

/** How long after the key the browser may still send a right click of its own for it. */
const SAME_KEY = 600;
let pressed = -SAME_KEY;

/** Whether the right click that is handled now was made with a key. */
export const byKey = () => performance.now() - pressed < SAME_KEY;

/**
 * The Menu key and Shift+F10 are a right click on what has the focus. Browsers send one at different
 * times, and some of them none, so this one is made here and theirs is left out.
 */
export function rightClickByKey() {
  window.addEventListener(
    "keydown",
    (event) => {
      if (event.key !== "ContextMenu" && !(event.key === "F10" && event.shiftKey)) return;
      event.preventDefault();
      if (event.repeat) return;
      const target = document.activeElement ?? document.body;
      const box = target.getBoundingClientRect();
      const place = target === document.body ? { clientX: innerWidth / 2, clientY: innerHeight / 3 } : { clientX: box.left + Math.min(16, box.width / 2), clientY: box.bottom - Math.min(8, box.height / 2) };
      pressed = performance.now();
      target.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, ...place }));
    },
    true,
  );
  window.addEventListener("pointerdown", () => (pressed = -SAME_KEY), true);
  window.addEventListener(
    "contextmenu",
    (event) => {
      if (!event.isTrusted || !byKey()) return;
      event.preventDefault();
      event.stopImmediatePropagation();
    },
    true,
  );
}
