import { ChevronLeft, ChevronRight, CircleCheck, Circle, Download, ExternalLink, Maximize, Minimize, Trash2, X } from "lucide-react";
import { type MouseEvent as Click, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { usePeers } from "../../core/link";
import { bytes, IconButton } from "../../ui/kit";
import { openMenu } from "../../ui/Menu";
import { Cannot } from "./Cannot";
import { fadeIn, fadeOut, flyBack, flyIn } from "./fly";
import { kindOf, type Shown } from "./kind";
import type { Size } from "./look";
import { Pages } from "./Pages";
import { download, openElsewhere } from "./phone";
import { Picture } from "./Picture";
import { Player } from "./Player";
import { swiper } from "./swipe";
import type { Stage } from "./Tools";
import { useIdle } from "./useIdle";
import { Words } from "./Words";
import "./viewer.css";

/** The selection of the page behind, which stays while one looks at what is in it. */
export interface Selection {
  count: number;
  has: (item: Shown) => boolean;
  toggle: (item: Shown) => void;
}

interface Props {
  items: Shown[];
  id: string;
  /** The phone they are on. */
  peer: string | undefined;
  onMove: (id: string) => void;
  onClose: () => void;
  /** Where the page shows its small picture, for it to grow out of and go back to. */
  tileOf?: (item: Shown) => Element | null;
  selection?: Selection;
  /** Deletes one, after a question. */
  onDelete?: (item: Shown) => void;
}

const day = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });

/** Larger ones are not asked for before one looks at them. */
const LARGE = 40e6;
/** What was asked for the moment the window is left has nobody to show itself to. */
const AT_MOST = 600;
/** Nothing flies for a person who asked for less motion: it fades where it is. */
const calm = matchMedia("(prefers-reduced-motion: reduce)");

function pictureIn(tile: Element | null | undefined): Size | undefined {
  const image = tile instanceof HTMLImageElement ? tile : tile?.querySelector("img");
  return image?.naturalWidth ? { width: image.naturalWidth, height: image.naturalHeight } : undefined;
}

/** Shows what is on the phone over the whole window, one after the other: pictures, videos, sounds, documents and words. */
export function Viewer({ items, id, peer, onMove, onClose, tileOf, selection, onDelete }: Props) {
  const panel = useRef<HTMLDivElement>(null);
  const back = useRef<HTMLDivElement>(null);
  const stage = useRef<HTMLDivElement>(null);
  const keys = useRef<((event: KeyboardEvent) => boolean) | null>(null);
  const [tools, setTools] = useState<HTMLElement | null>(null);
  const [room, setRoom] = useState<Size>();
  const [ready, setReady] = useState<ReadonlySet<string>>(new Set());
  const [full, setFull] = useState(false);
  const [first] = useState(id);
  const [small] = useState(() => pictureIn(tileOf?.(items.find((item) => item.id === id)!)));
  const online = usePeers()?.find((phone) => phone.id === peer)?.online ?? false;
  const idle = useIdle(panel, full);

  const at = items.findIndex((item) => item.id === id);
  const item = items[at];
  const kind = item && kindOf(item);
  const last = useRef(at);
  if (at >= 0) last.current = at;

  const step = (by: number) => {
    const next = items[at + by];
    if (next) onMove(next.id);
  };

  // Deleted meanwhile: the one that took its place, or none are left.
  useEffect(() => {
    if (item) return;
    const next = items[Math.min(last.current, items.length - 1)];
    if (next) onMove(next.id);
    else onClose();
  }, [item, items, onMove, onClose]);

  useLayoutEffect(() => {
    const element = stage.current!;
    const measure = () => setRoom({ width: element.clientWidth, height: element.clientHeight });
    measure();
    const watcher = new ResizeObserver(measure);
    watcher.observe(element);
    return () => watcher.disconnect();
  }, []);

  const place = () => stage.current?.querySelector<HTMLElement>("[data-on] [data-place]:not([data-moved='true'] *)") ?? null;
  const around = () => panel.current!.querySelectorAll(".viewer-bar, .viewer-step, .player-bar");

  // It grows out of its tile, once, while everything around it fades in.
  const flown = useRef(false);
  useLayoutEffect(() => {
    if (!room || flown.current) return;
    flown.current = true;
    const tile = !calm.matches && item && tileOf?.(item);
    const picture = place();
    fadeIn(back.current!);
    around().forEach(fadeIn);
    if (tile && small && picture?.offsetWidth) flyIn(picture, tile);
    else fadeIn(stage.current!);
  }, [room]);

  const before = useRef<HTMLElement | null>(null);
  const leaving = useRef(false);
  const leave = () => {
    if (leaving.current) return;
    leaving.current = true;
    const tile = !calm.matches && item && tileOf?.(item);
    const picture = place();
    const flies = tile && pictureIn(tile) && picture?.offsetWidth && !document.fullscreenElement;
    panel.current!.dataset.leaving = "true";
    if (document.fullscreenElement) void document.exitFullscreen();
    const moves = [fadeOut(back.current!), ...[...around()].map(fadeOut), flies ? flyBack(picture, tile) : fadeOut(stage.current!)];
    before.current?.focus({ preventScroll: true });
    const late = new Promise((done) => setTimeout(done, AT_MOST));
    void Promise.race([Promise.allSettled(moves.map(({ finished }) => finished)), late]).then(onClose);
  };

  const fill = () => void (document.fullscreenElement ? document.exitFullscreen() : document.documentElement.requestFullscreen()).catch(() => {});
  useEffect(() => {
    const changed = () => setFull(document.fullscreenElement !== null);
    document.addEventListener("fullscreenchange", changed);
    return () => {
      document.removeEventListener("fullscreenchange", changed);
      if (document.fullscreenElement) void document.exitFullscreen();
    };
  }, []);

  const press = (event: KeyboardEvent): boolean => {
    const { key, target, altKey, ctrlKey, shiftKey } = event;
    const element = target as HTMLElement;
    if (key === "Escape") document.fullscreenElement ? void document.exitFullscreen() : leave();
    else if (altKey && key === "ArrowLeft") leave();
    else if (key === "Tab") {
      const stops = [...panel.current!.querySelectorAll<HTMLElement>("button:not(:disabled), input:not(:disabled), [tabindex='0']")].filter((stop) => stop.offsetWidth > 0);
      const here = stops.indexOf(element);
      stops.at((here + (shiftKey ? -1 : 1)) % stops.length)?.focus();
    } else if (ctrlKey || altKey || (element.tagName === "INPUT" && (element as HTMLInputElement).type !== "range")) return false;
    // A button that the keyboard went to is pressed by it.
    else if ((key === " " || key === "Enter") && element.matches("button:focus-visible")) return false;
    else if (element.matches("input[type='range']:focus-visible") && key.startsWith("Arrow") && !shiftKey) return false;
    else if (key === " " && selection && (selection.count > 0 || kind === "picture")) item && selection.toggle(item);
    else if (keys.current?.(event)) return true;
    else if (key === "ArrowLeft") step(-1);
    else if (key === "ArrowRight") step(1);
    else if (key.toLowerCase() === "f") fill();
    else if (key === "Delete" && onDelete && online) item && onDelete(item);
    else return false;
    return true;
  };

  const latest = useRef({ press, step, leave });
  latest.current = { press, step, leave };
  const swipe = useMemo(() => swiper((by) => latest.current.step(by)), []);

  useEffect(() => {
    before.current = document.activeElement as HTMLElement | null;
    panel.current?.focus({ preventScroll: true });
    const pressed = (event: KeyboardEvent) => {
      if (leaving.current || document.querySelector(".shade, .popover") || !latest.current.press(event)) return;
      event.preventDefault();
      event.stopImmediatePropagation();
    };
    // The mouse's button for going back does that here too, and leaves the page where it is.
    const backed = (event: MouseEvent) => {
      if (event.button !== 3 && event.button !== 4) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      if (event.button === 3) latest.current.leave();
    };
    window.addEventListener("keydown", pressed, true);
    window.addEventListener("mouseup", backed, true);
    return () => {
      window.removeEventListener("keydown", pressed, true);
      window.removeEventListener("mouseup", backed, true);
    };
  }, []);

  /** The rest of the double click that somebody opened it with lands here, and means nothing here. */
  const used = useRef(false);
  const early = (event: Click) => {
    if (event.type === "click" && event.detail < 2) used.current = true;
    if (!used.current) event.stopPropagation();
  };

  /** A click beside a picture closes it. What takes the pointer along gets the click too, so what is really there counts. */
  const beside = ({ clientX, clientY }: Click) => {
    if (document.elementFromPoint(clientX, clientY)?.matches(".viewer-stage, .viewer-one, .look[data-near='false'], .player")) leave();
  };

  if (!item) return null;
  const selected = selection?.has(item) ?? false;
  const shared: Omit<Stage, "active"> | undefined = room && { peer, online, room, tools, keys, swipe };
  // The ones beside a picture come once that is here, so that they are there at once.
  const neighbours = ready.has(id) ? [items[at - 1], items[at + 1]].filter((one) => one && kindOf(one) === "picture" && (one.size ?? 0) < LARGE) : [];
  const pictures = kind === "picture" ? [...neighbours, item] : neighbours;

  return createPortal(
    <div
      ref={panel}
      className="viewer"
      role="dialog"
      aria-modal="true"
      aria-label={item.name}
      tabIndex={-1}
      data-idle={idle}
      // The page behind has its own answers to all of these.
      onKeyDown={(event) => event.stopPropagation()}
      onPointerDown={(event) => event.stopPropagation()}
      onContextMenu={(event) => {
        event.stopPropagation();
        openMenu(event, item.name, [
          { icon: ExternalLink, label: "Open in another program", disabled: !online, run: () => openElsewhere(item) },
          { icon: Download, label: "Download", disabled: !online, run: () => download([item]) },
          "line",
          selection && { icon: selected ? CircleCheck : Circle, label: selected ? "Unselect" : "Select", keys: "Space", run: () => selection.toggle(item) },
          { icon: full ? Minimize : Maximize, label: full ? "Leave full screen" : "Full screen", keys: "F", run: fill },
          "line",
          onDelete && { icon: Trash2, label: "Delete", keys: "Delete", danger: true, disabled: !online, run: () => onDelete(item) },
        ]);
      }}
    >
      <div ref={back} className="viewer-back" />
      <header className="viewer-bar">
        <span className="viewer-name selectable" title={item.name}>
          {item.name}
        </span>
        <span className="viewer-facts dim num" aria-live="polite">
          {items.length > 1 && `${at + 1} of ${items.length} · `}
          {day.format(item.date)}
          {item.size ? ` · ${bytes(item.size)}` : ""}
        </span>
        <span className="spacer" />
        <span ref={setTools} className="viewer-tools" />
        <IconButton icon={full ? Minimize : Maximize} label={full ? "Leave full screen (F)" : "Full screen (F)"} onClick={fill} />
        <IconButton icon={ExternalLink} label="Open in another program" disabled={!online} onClick={() => openElsewhere(item)} />
        <IconButton icon={Download} label="Download" disabled={!online} onClick={() => download([item])} />
        {onDelete && <IconButton icon={Trash2} label="Delete" disabled={!online} onClick={() => onDelete(item)} />}
        {selection && (
          <button type="button" className="viewer-select" role="checkbox" aria-checked={selected} aria-label={selected ? "Selected" : "Select"} title={`${selected ? "Unselect" : "Select"}${kind === "picture" || selection.count > 0 ? " (Space)" : ""}`} onClick={() => selection.toggle(item)}>
            {selected ? <CircleCheck size={17} /> : <Circle size={17} />}
            {selection.count > 0 && <span className="num">{selection.count} selected</span>}
          </button>
        )}
        <IconButton icon={X} label="Close (Esc)" onClick={leave} />
      </header>
      <div ref={stage} className="viewer-stage" onClickCapture={early} onDoubleClickCapture={early} onClick={beside}>
        {shared && (
          <>
            {pictures.map((one) => (
              <div key={one.id} className="viewer-one" data-on={one === item ? "" : undefined} hidden={one !== item}>
                <Picture item={one} small={one.id === first ? small : undefined} {...shared} active={one === item} onReady={() => setReady((known) => new Set(known).add(one.id))} />
              </div>
            ))}
            {kind !== "picture" && (
              <div key={item.id} className="viewer-one" data-on="">
                {(kind === "video" || kind === "sound") && <Player item={item} small={item.id === first ? small : undefined} sound={kind === "sound"} starts={item.id === first} full={full} onFull={fill} {...shared} active />}
                {kind === "pages" && <Pages item={item} {...shared} active />}
                {kind === "words" && <Words item={item} {...shared} active />}
                {kind === "other" && (
                  <Cannot item={item} title={item.name} online={online}>
                    Orither does not show this kind of file.
                  </Cannot>
                )}
              </div>
            )}
          </>
        )}
      </div>
      {at > 0 && (
        <button type="button" className="viewer-step" data-to="before" aria-label="The one before" title="The one before (Left)" onClick={() => step(-1)}>
          <ChevronLeft size={24} />
        </button>
      )}
      {at < items.length - 1 && (
        <button type="button" className="viewer-step" data-to="after" aria-label="The next one" title="The next one (Right)" onClick={() => step(1)}>
          <ChevronRight size={24} />
        </button>
      )}
    </div>,
    document.body,
  );
}
