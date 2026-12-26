import { Check, Copy, type LucideIcon } from "lucide-react";
import { AnimatePresence } from "motion/react";
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type MouseEvent as ReactMouseEvent, type PointerEvent, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";

import { call } from "../core/link";
import { store, useStore } from "../core/store";
import { boxOf, byLetter, placed, tidy, type Entry, type Item, type Point } from "./entries";
import { byKey, wordsAt, writesIn } from "./rightClick";
import { useLeaving } from "./useLeaving";

export type { Entry, Item, Point } from "./entries";

/** Under an element's corner, for a menu that its button opens. */
export function under(element: Element): Point {
  const box = element.getBoundingClientRect();
  return { x: box.left, y: box.bottom + 4 };
}

/** Escape closes what has the focus, and goes no further: with nothing to close, it leaves the page. */
export const onEscape = (close: () => void) => (event: ReactKeyboardEvent) => {
  if (event.key !== "Escape" || event.defaultPrevented) return;
  event.preventDefault();
  close();
};

/** What the arrow keys do in a menu or a row of choices: the next one, round to the first. */
export function moveFocus(event: ReactKeyboardEvent<HTMLElement>, keys: { next: string[]; back: string[] }, among = "button:not(:disabled)") {
  const items = [...event.currentTarget.querySelectorAll<HTMLElement>(among)];
  const at = items.indexOf(document.activeElement as HTMLElement);
  const step = keys.next.includes(event.key) ? 1 : keys.back.includes(event.key) ? -1 : 0;
  // From none, down leads to the first and up to the last.
  const to = event.key === "Home" ? 0 : event.key === "End" ? items.length - 1 : step ? (Math.max(at, step > 0 ? -1 : 0) + step + items.length) % items.length : -1;
  if (to < 0 || items.length === 0) return undefined;
  event.preventDefault();
  items[to].focus();
  return items[to];
}

interface Floats {
  /** What opened it, or the point it opens at. */
  anchor: RefObject<HTMLElement | null> | Point;
  align?: "start" | "end";
  onClose: () => void;
  className?: string;
  children: ReactNode;
}

function Panel({ anchor, align, onClose, className, children }: Floats) {
  const panel = useRef<HTMLDivElement>(null);
  const [at, setAt] = useState({ top: 0, left: 0, origin: "top left" });
  const leaving = useLeaving(panel);
  const close = useRef(onClose);
  close.current = onClose;
  const opener = "current" in anchor ? anchor.current : null;
  const from = useRef(anchor);
  const before = useRef<HTMLElement | null>(null);

  useLayoutEffect(() => {
    // Looked at now, since what is inside takes the focus next.
    before.current ??= opener ?? (document.activeElement as HTMLElement | null);
    if (!panel.current) return;
    const box = "current" in from.current ? from.current.current?.getBoundingClientRect() : boxOf(from.current);
    // Its own size, not the one it grows from.
    const { offsetWidth: width, offsetHeight: height } = panel.current;
    if (box) setAt(placed(box, { width, height }, { width: window.innerWidth, height: window.innerHeight }, align));
  }, [align, opener]);

  useEffect(() => {
    if (leaving) return;
    const inside = (target: EventTarget | null) => panel.current?.contains(target as Node) ?? false;
    const leave = (event: Event) => {
      if (event instanceof KeyboardEvent) {
        if (event.key !== "Escape") return;
        event.preventDefault();
        event.stopPropagation();
      } else if (inside(event.target) || (event.type === "pointerdown" && opener?.contains(event.target as Node))) return;
      close.current();
    };
    const gone = () => close.current();
    window.addEventListener("keydown", leave, true);
    window.addEventListener("pointerdown", leave, true);
    window.addEventListener("wheel", leave, { capture: true, passive: true });
    window.addEventListener("resize", gone);
    window.addEventListener("blur", gone);
    return () => {
      window.removeEventListener("keydown", leave, true);
      window.removeEventListener("pointerdown", leave, true);
      window.removeEventListener("wheel", leave, true);
      window.removeEventListener("resize", gone);
      window.removeEventListener("blur", gone);
      // The keyboard goes on from where it was, unless something else has taken it.
      if (!document.hasFocus() || inside(document.activeElement) || document.activeElement === document.body) before.current?.focus({ preventScroll: true });
    };
  }, [leaving, opener]);

  return (
    <div ref={panel} className={className ? `popover floating ${className}` : "popover floating"} data-leaving={leaving} style={{ top: at.top, left: at.left, transformOrigin: at.origin }}>
      {children}
    </div>
  );
}

/**
 * A panel that opens from what was clicked, or at a point, on the side with room for it. It closes on
 * Escape, on a click or a scroll elsewhere, and when the window is left. The class `popover` also tells
 * WhatsApp Web's view to step aside.
 */
export function Popover({ open, ...panel }: Floats & { open: boolean }) {
  return createPortal(<AnimatePresence>{open && <Panel key="panel" {...panel} />}</AnimatePresence>, document.body);
}

const ITEMS = ".menu-item:not(:disabled)";

/** The entry under the pointer is the one the keyboard is on, so that never two are lit. */
function follow({ type, target, currentTarget }: PointerEvent<HTMLElement>) {
  const wanted = (type === "pointermove" && (target as Element).closest<HTMLElement>(ITEMS)) || currentTarget;
  // One that is on its way out has given the focus back already.
  if (wanted !== document.activeElement && currentTarget.contains(document.activeElement)) wanted.focus({ preventScroll: true });
}

/** The entries of a menu, worked with the arrow keys and by their first letters. */
function List({ label, onClose, unlit = false, children }: { label: string; onClose: () => void; /** Nothing is lit until the pointer or a key gets there. */ unlit?: boolean; children: ReactNode }) {
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const first = unlit ? null : (list.current?.querySelector<HTMLElement>('[aria-checked="true"]') ?? list.current?.querySelector<HTMLElement>(ITEMS) ?? list.current?.querySelector<HTMLElement>("button:not(:disabled)"));
    (first ?? list.current)?.focus({ preventScroll: true });
  }, [unlit]);
  const keys = (event: ReactKeyboardEvent<HTMLElement>) => {
    if (event.key === "Tab") {
      event.preventDefault();
      onClose();
    } else if (event.key.length === 1 && event.key !== " " && !event.ctrlKey && !event.altKey && !event.metaKey) {
      const items = [...event.currentTarget.querySelectorAll<HTMLElement>(ITEMS)];
      const next = byLetter(items.map((item) => item.textContent ?? ""), items.indexOf(document.activeElement as HTMLElement), event.key);
      items[next]?.focus();
      event.preventDefault();
    } else moveFocus(event, { next: ["ArrowDown"], back: ["ArrowUp"] });
    // The page behind has keys of its own.
    event.stopPropagation();
  };
  return (
    <div ref={list} className="menu" role="menu" aria-label={label} tabIndex={-1} onKeyDown={keys} onPointerMove={follow} onPointerLeave={follow} onContextMenu={(event) => event.preventDefault()}>
      {children}
    </div>
  );
}

/** The menu of a button: actions or choices, given as `MenuItem`s. */
export function Menu({ label, children, ...popover }: Omit<Floats, "className"> & { open: boolean; label: string }) {
  return (
    <Popover {...popover}>
      <List label={label} onClose={popover.onClose}>
        {children}
      </List>
    </Popover>
  );
}

export function MenuItem({ icon: Icon, checked, tone, disabled, keys, onPick, children }: { icon?: LucideIcon; checked?: boolean; tone?: "danger"; disabled?: boolean; keys?: string; onPick: () => void; children: ReactNode }) {
  return (
    <button type="button" className="menu-item" role={checked === undefined ? "menuitem" : "menuitemradio"} aria-checked={checked} data-tone={tone} disabled={disabled} onClick={onPick}>
      {Icon && <Icon size={16} />}
      <span>{children}</span>
      {keys && <kbd>{keys}</kbd>}
      {checked && <Check size={15} />}
    </button>
  );
}

interface Opened {
  at: Point;
  label: string;
  entries: (Item | "line")[];
  top?: ReactNode;
  /** Whether a key opened it, so that the first entry is lit. */
  lit: boolean;
}

/** The menu that is open. There is one for the whole window. */
const opened = store<Opened | null>(null);

export const closeMenu = () => opened.set(null);

type Where = Point | Element | ReactMouseEvent | MouseEvent;

function pointOf(where: Where): Point {
  if (where instanceof Element) return under(where);
  return "clientX" in where ? { x: where.clientX, y: where.clientY } : where;
}

/**
 * Opens the context menu where the pointer is, or under an element. `top` is shown above the entries,
 * for what is not one, such as a row of reactions, and closes the menu itself (`closeMenu`).
 */
export function openMenu(where: Where, label: string, entries: Entry[], top?: ReactNode) {
  if ("preventDefault" in where) where.preventDefault();
  const at = pointOf(where);
  const words = "clientX" in where ? wordsAt(at) : "";
  const own = tidy(entries);
  const copy = { icon: Copy, label: own.length > 0 ? "Copy selected words" : "Copy", keys: "Ctrl+C", run: () => void call("clipboard", "copy", { text: words }) };
  const all = tidy([words !== "" && copy, "line", ...own]);
  opened.set(all.length > 0 || top ? { at, label, entries: all, top, lit: byKey() } : null);
}

/**
 * Gives an element its context menu: `<button {...menuOf("Maps", () => [...])}>`. The entries are made
 * when it opens. A field inside the element keeps its own menu, and so does what lies on top with one.
 */
export const menuOf = (label: string, entries: () => Entry[]) => ({
  onContextMenu: (event: ReactMouseEvent) => {
    if (!event.defaultPrevented && !writesIn(event.target as HTMLInputElement)) openMenu(event, label, entries());
  },
});

const pick = ({ run }: Item) => () => {
  closeMenu();
  run();
};

/** Shows the context menu. It is in the window once. */
export function ContextMenu() {
  const menu = useStore(opened);
  return createPortal(
    <AnimatePresence>
      {menu && (
        <Panel key={`${menu.at.x} ${menu.at.y} ${menu.label}`} anchor={menu.at} onClose={closeMenu}>
          <List label={menu.label} onClose={closeMenu} unlit={!menu.lit}>
            {menu.top}
            {menu.entries.map((entry, index) =>
              entry === "line" ? (
                <hr key={index} />
              ) : (
                <MenuItem key={index} icon={entry.icon} checked={entry.checked} tone={entry.danger ? "danger" : undefined} disabled={entry.disabled} keys={entry.keys} onPick={pick(entry)}>
                  {entry.label}
                </MenuItem>
              ),
            )}
          </List>
        </Panel>
      )}
    </AnimatePresence>,
    document.body,
  );
}
