import { type ComponentType, type KeyboardEvent, memo, type MouseEvent, type PointerEvent, type ReactNode, type Ref, useEffect, useId, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState } from "react";

import { byKey, writesIn } from "../../ui/rightClick";
import { type Box, laidOut, MOVES, type Shape } from "./layout";
import { caught, everything, NONE, only, type Picked, stretched, toggled } from "./selection";
import "./collection.css";

export interface Thing {
  id: string;
  name: string;
}

export interface TileProps<T> {
  item: T;
  picked: boolean;
}

/** What a page can ask of its list. */
export interface Hold {
  tileOf: (id: string) => HTMLElement | null;
  /** Scrolls as far as it takes to have one in view. */
  reveal: (id: string) => void;
}

interface Props<T extends Thing> {
  ref?: Ref<Hold>;
  label: string;
  items: T[];
  /** How the list falls into named groups, in its order. */
  groups?: { name: string; count: number }[];
  shape: Shape;
  /** What one looks like. In it, `data-check` is what takes one along with a click. */
  Tile: ComponentType<TileProps<T>>;
  picked: Picked;
  onPick: (picked: Picked) => void;
  /** One click opens as long as nothing is selected, and from then on it selects. Otherwise one selects, and two open. */
  quick?: boolean;
  onOpen: (item: T) => void;
  /** The menu of one, or of an empty place. What it is opened on is selected before, unless the list is a quick one. */
  onMenu: (where: MouseEvent | Element, item?: T) => void;
  /** What is dragged when one is taken by its `data-grip`: it, or all that is selected if it is among them. Without this, that draws a lasso too. */
  onCarry?: (item: T, press: globalThis.PointerEvent, begins: () => void) => void;
  /** The keys that only this page has. It says whether it was one of them. */
  onKey?: (event: KeyboardEvent) => boolean;
  /** What is said where there is nothing. */
  empty?: ReactNode;
}

/** How large the desktop's text is, in pixels, which what holds words grows with. */
export const rem = () => parseFloat(getComputedStyle(document.documentElement).fontSize);

/** How much is there beside what is in view, so that a flick of the wheel finds it drawn. */
const BESIDE = 700;
/** Scrolling this far looks anew at what is in view. */
const STEP = 120;
/** How far the pointer goes with the button held before that is meant. */
const MEANT = 5;
/** This near to an edge, a lasso scrolls the list, faster the further out the pointer is. */
const EDGE = 48;
const FASTEST = 1.6;
/** Letters typed one after the other look for a name that begins with them all. */
const TYPED_WITHIN = 800;
/** What the bar of a selection covers. */
const BAR = 72;

export const boxStyle = ({ x, y, width, height }: Box) => ({ transform: `translate(${x}px, ${y}px)`, width, height });

interface SlotProps extends Box {
  dom: string;
  index: number;
  count: number;
  item: Thing;
  picked: boolean;
  at: boolean;
  Tile: ComponentType<TileProps<never>>;
}

const Slot = memo(function Slot({ dom, index, count, item, picked, at, Tile, ...box }: SlotProps) {
  return (
    <div id={dom} className="slot" role="option" aria-label={item.name} aria-selected={picked} aria-posinset={index + 1} aria-setsize={count} data-index={index} data-at={at || undefined} style={boxStyle(box)}>
      <Tile item={item as never} picked={picked} />
    </div>
  );
});

/**
 * A long list of pictures or files: only what is near the view is in the page, so that tens of thousands
 * scroll as well as ten. It has the selection a file manager has: clicks with Ctrl and Shift, a lasso,
 * and the keys.
 */
export function Collection<T extends Thing>({ ref, label, items, groups, shape, Tile, picked, onPick, quick = false, onOpen, onMenu, onCarry, onKey, empty }: Props<T>) {
  const name = useId();
  const frame = useRef<HTMLDivElement>(null);
  const inner = useRef<HTMLDivElement>(null);
  const band = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  const [view, setView] = useState({ top: 0, height: 0 });

  const order = useMemo(() => items.map(({ id }) => id), [items]);
  const counts = groups?.map(({ count }) => count).join() ?? String(items.length);
  const layout = useMemo(() => laidOut(items.length ? counts.split(",").map(Number) : [], width, shape), [items.length, counts, width, shape]);
  const [from, to] = width > 0 ? layout.between(view.top - BESIDE, view.top + view.height + STEP + BESIDE) : [0, 0];

  const latest = useRef({ layout, order, onPick });
  latest.current = { layout, order, onPick };

  /** The first one in view and how far it is above the edge, which stay when the tiles change their size. */
  const stays = useRef({ index: 0, by: 0 });
  const look = () => {
    const { scrollTop, clientHeight } = frame.current!;
    const top = Math.floor(scrollTop / STEP) * STEP;
    setView((view) => (view.top === top && view.height === clientHeight ? view : { top, height: clientHeight }));
    const [index] = latest.current.layout.between(scrollTop, scrollTop + clientHeight);
    stays.current = { index, by: index ? scrollTop - latest.current.layout.box(index).y : 0 };
  };

  useLayoutEffect(() => {
    const measure = () => {
      setWidth(inner.current!.clientWidth);
      look();
    };
    measure();
    const watcher = new ResizeObserver(measure);
    watcher.observe(frame.current!);
    return () => watcher.disconnect();
  }, []);

  useLayoutEffect(() => {
    const { index, by } = stays.current;
    if (index > 0 && index < items.length) frame.current!.scrollTop = layout.box(index).y + by;
  }, [width, shape]);

  const tileOf = (id: string) => document.getElementById(`${name}${order.indexOf(id)}`);
  const reveal = (id: string) => {
    const index = order.indexOf(id);
    if (index < 0 || !width) return;
    const element = frame.current!;
    const { y, height } = layout.box(index);
    const [top, bottom] = [y - shape.heading, y + height + BAR];
    if (top < element.scrollTop) element.scrollTop = top;
    else if (bottom > element.scrollTop + element.clientHeight) element.scrollTop = bottom - element.clientHeight;
    look();
  };
  useImperativeHandle(ref, () => ({ tileOf, reveal }));

  // The next list takes over from the one before, as when a folder is opened with the keyboard.
  useEffect(() => {
    if (document.activeElement === document.body) {
      frame.current!.focus({ preventScroll: true });
      // Where the focus is shows with the next key.
      frame.current!.dataset.quiet = "";
    }
    if (picked.at !== undefined) reveal(picked.at);
  }, [width > 0]);

  const itemAt = (target: EventTarget) => {
    const slot = (target as Element).closest<HTMLElement>("[data-index]");
    return slot ? items[Number(slot.dataset.index)] : undefined;
  };

  // The pointer

  /** A lasso ends with a click that is none. */
  const dragged = useRef(false);
  const press = (event: PointerEvent) => {
    dragged.current = false;
    const element = frame.current!;
    element.dataset.quiet = "";
    const edges = element.getBoundingClientRect();
    if (event.button !== 0 || event.pointerType === "touch" || event.clientX >= edges.left + element.clientWidth) return;
    const target = event.target as Element;
    const taken = itemAt(target);
    if (onCarry && taken && target.closest("[data-grip]") && !target.closest("[data-check]") && !event.ctrlKey && !event.shiftKey) {
      return onCarry(taken, event.nativeEvent, () => void (dragged.current = true));
    }

    const inside = ({ clientX, clientY }: { clientX: number; clientY: number }) => {
      const { left, top } = inner.current!.getBoundingClientRect();
      return { x: clientX - left, y: clientY - top };
    };
    const [start, base, adds] = [inside(event), picked, event.ctrlKey || event.shiftKey];
    const over = new AbortController();
    const { signal } = over;
    let last: { clientX: number; clientY: number } = event;
    let [frames, time, seen] = [0, 0, ""];

    const draw = (now: number) => {
      const beyond = last.clientY < edges.top + EDGE ? last.clientY - edges.top - EDGE : last.clientY > edges.bottom - EDGE ? last.clientY - edges.bottom + EDGE : 0;
      if (time) element.scrollTop += Math.max(-1, Math.min(1, beyond / EDGE / 2)) * FASTEST * (now - time);
      time = now;
      const { x, y } = inside(last);
      const { clientWidth: across, clientHeight: down } = inner.current!;
      const [left, right] = [Math.max(-24, Math.min(start.x, x)), Math.min(across + 24, Math.max(start.x, x))];
      const [top, bottom] = [Math.max(0, Math.min(start.y, y)), Math.min(Math.max(down, element.clientHeight - 8), Math.max(start.y, y))];
      const area = { x: left, y: top, width: Math.max(0, right - left), height: Math.max(0, bottom - top) };
      const { transform, width, height } = boxStyle(area);
      Object.assign(band.current!.style, { transform, width: `${width}px`, height: `${height}px` });
      const { layout, order, onPick } = latest.current;
      const hits = layout.touched(area);
      const found = hits.join();
      if (found !== seen || !dragged.current) onPick(caught(base, hits.map((index) => order[index]), adds));
      seen = found;
      dragged.current = true;
      frames = requestAnimationFrame(draw);
    };
    const end = () => {
      over.abort();
      cancelAnimationFrame(frames);
      band.current!.hidden = true;
    };
    window.addEventListener(
      "pointermove",
      (move) => {
        last = move;
        if (frames || Math.hypot(move.clientX - event.clientX, move.clientY - event.clientY) < MEANT) return;
        element.setPointerCapture(event.pointerId);
        band.current!.hidden = false;
        frames = requestAnimationFrame(draw);
      },
      { signal },
    );
    window.addEventListener("pointerup", end, { signal });
    window.addEventListener("pointercancel", end, { signal });
    window.addEventListener(
      "keydown",
      (key) => {
        if (key.key !== "Escape" || !frames) return;
        key.preventDefault();
        key.stopImmediatePropagation();
        end();
        latest.current.onPick(base);
      },
      { signal, capture: true },
    );
  };

  /** What was selected before the first of two clicks, which is selected again with the second. */
  const before = useRef<Picked>(null);
  const click = (event: MouseEvent) => {
    if (dragged.current) return;
    const item = itemAt(event.target);
    const adds = event.ctrlKey || event.metaKey;
    if (!item) {
      if (!adds && !event.shiftKey && picked.ids.size) onPick({ ...NONE, at: picked.at });
      return;
    }
    const { id } = item;
    const several = quick ? picked.ids.size > 0 : picked.ids.size > 1 && picked.ids.has(id);
    if (event.shiftKey) onPick(stretched(picked, order, id, quick || adds));
    else if (adds || (event.target as Element).closest("[data-check]")) onPick(toggled(picked, id));
    else if (event.detail > 0 && event.detail % 2 === 0) {
      if (before.current) onPick({ ...before.current, at: id });
      onOpen(item);
    } else {
      before.current = several ? picked : null;
      if (quick && !several) onOpen(item);
      else onPick(quick ? toggled(picked, id) : only(id));
    }
  };

  const menu = (event: MouseEvent) => {
    const here = picked.at === undefined ? undefined : items[order.indexOf(picked.at)];
    const item = byKey() ? here : itemAt(event.target);
    event.preventDefault();
    if (item && !quick && !picked.ids.has(item.id)) onPick(only(item.id));
    onMenu((byKey() && item && tileOf(item.id)) || event, item);
  };

  // The keyboard

  const typed = useRef({ letters: "", at: 0 });
  const find = (letter: string) => {
    const now = performance.now();
    const letters = (now - typed.current.at < TYPED_WITHIN ? typed.current.letters : "") + letter.toLocaleLowerCase();
    typed.current = { letters, at: now };
    const here = Math.max(0, order.indexOf(picked.at ?? ""));
    // The same letter again goes on to the next one, and more letters stay with the one they fit.
    const first = letters.length === 1 ? here + 1 : here;
    return Array.from(items, (_, step) => (first + step) % items.length).find((index) => items[index].name.toLocaleLowerCase().startsWith(letters));
  };

  const goTo = (index: number, { shiftKey = false, ctrlKey = false } = {}) => {
    const id = order[index];
    onPick(shiftKey ? stretched(picked, order, id, false) : quick ? { ...picked, from: id, at: id } : ctrlKey ? { ...picked, at: id } : only(id));
    reveal(id);
  };

  const keys = (event: KeyboardEvent) => {
    const { key } = event;
    delete frame.current!.dataset.quiet;
    const here = picked.at === undefined ? -1 : order.indexOf(picked.at);
    if (event.altKey || event.metaKey) return;
    if (onKey?.(event)) return event.preventDefault();
    if (!items.length) return;
    if (MOVES.has(key)) goTo(here < 0 ? (key === "End" ? items.length - 1 : 0) : layout.moved(here, key, view.height - BAR), event);
    else if (key === "Enter" && here >= 0) onOpen(items[here]);
    else if (key === " " && here >= 0 && performance.now() - typed.current.at > TYPED_WITHIN) onPick(toggled(picked, order[here]));
    else if (key.length === 1 && !event.ctrlKey) {
      const found = find(key);
      if (found !== undefined) goTo(found);
    } else return;
    event.preventDefault();
  };

  // These two are the page's, wherever in it the focus is.
  const wide = useRef<(event: globalThis.KeyboardEvent) => void>(() => {});
  wide.current = (event) => {
    if (event.defaultPrevented || writesIn(event.target as HTMLInputElement) || document.querySelector(".viewer, .shade, .popover")) return;
    if (event.key === "a" && event.ctrlKey && !event.altKey && !event.shiftKey) onPick(everything(picked, order));
    else if (event.key === "Escape" && picked.ids.size) onPick({ ...NONE, at: picked.at });
    else return;
    event.preventDefault();
  };
  useEffect(() => {
    const pressed = (event: globalThis.KeyboardEvent) => wide.current(event);
    window.addEventListener("keydown", pressed);
    return () => window.removeEventListener("keydown", pressed);
  }, []);

  const at = picked.at === undefined ? -1 : order.indexOf(picked.at);
  return (
    <div
      ref={frame}
      className="collection"
      role="listbox"
      aria-label={label}
      aria-multiselectable="true"
      aria-activedescendant={at >= from && at < to ? `${name}${at}` : undefined}
      tabIndex={0}
      data-quick={quick || undefined}
      data-selecting={picked.ids.size > 0 || undefined}
      onScroll={look}
      onPointerDown={press}
      onClick={click}
      onContextMenu={menu}
      onKeyDown={keys}
    >
      <div ref={inner} className="collection-inner" style={{ height: layout.height }}>
        {layout.sections.map(({ first, count, top, height }, index) => {
          const title = groups?.[index].name;
          const shown = items.slice(Math.max(from, first), Math.max(0, Math.min(to, first + count)));
          return (
            <section key={index} role={title ? "group" : "presentation"} aria-label={title} style={{ height }}>
              {title && <h2>{title}</h2>}
              {shown.map((item, place) => {
                const index = Math.max(from, first) + place;
                const { y, ...box } = layout.box(index);
                return <Slot key={item.id} dom={`${name}${index}`} index={index} count={items.length} item={item} picked={picked.ids.has(item.id)} at={index === at} Tile={Tile as ComponentType<TileProps<never>>} y={y - top} {...box} />;
              })}
            </section>
          );
        })}
        <div ref={band} className="lasso" hidden />
        {items.length === 0 && empty}
      </div>
    </div>
  );
}
