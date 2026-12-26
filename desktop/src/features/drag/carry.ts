import { open } from "@tauri-apps/plugin-dialog";
import { FolderDown, GripVertical } from "lucide-react";

import { announce, dismiss } from "../../core/island";
import { call } from "../../core/link";
import { wanted } from "../viewer/phone";
import { type Carried, show } from "./look";
import { hover, leave, letGo } from "./places";
import { type Fetched, rest, roughly, share, together } from "./plan";

/** How far the pointer goes with the button held before that is meant. */
const MEANT = 5;
/** So many bytes are fetched as soon as they are dragged. More only once they leave the window, as they may be on their way to another folder. */
const SMALL = 24_000_000;
/** What takes longer than this, in seconds, is better saved in a folder than held, unless it is nearly here by now. */
const TOO_LONG = 12;
const NEARLY = 4;
const LASTS = 10_000;
/** The window may hear of what was let go of over it a little after it hears that the drag is over. */
const LATE = 500;

/** What the desktop drags for this window now. */
let away: Carried | undefined;

/** What is dragged over the window, if it came from here. */
export const cameFromHere = () => away;

/** Files that are fetched while the person holds them. */
class Fetching {
  ready = false;
  failed = false;
  /** From 0 to 1, if that can be known. */
  part?: number;
  /** Whether a folder is offered instead of waiting. */
  isLong = false;
  /** How much was here when this was first told, and when. They may be on their way since an earlier drag. */
  private first?: { part: number; at: number };

  /** `hears` is told of every change. */
  constructor(
    readonly carried: Carried,
    public hears: () => void,
  ) {}

  async run() {
    try {
      await call("drag", "fetch", { files: this.carried.files.map((file) => ({ ...wanted(file), date: file.date })) }, this.carried.files[0].phone);
      this.ready = true;
    } catch {
      this.failed = true;
    }
    if (latest === this) this.hears();
  }

  told(fetched: Fetched) {
    this.part = share(
      this.carried.files.map(({ size }) => size),
      fetched,
    );
    if (this.part !== undefined) this.first ??= { part: this.part, at: performance.now() };
    const rest = this.rest ?? 0;
    this.isLong = rest > (this.isLong ? NEARLY : TOO_LONG);
    this.hears();
  }

  /** How long the rest takes, in seconds, once that can be known. */
  get rest() {
    return this.first && rest(this.part, (performance.now() - this.first.at) / 1000, this.first.part);
  }
}

/** Only one drag's files are fetched at a time. */
let latest: Fetching | undefined;

/** The files that are fetched for a drag are this far. */
export const told = (fetched: Fetched) => latest?.told(fetched);

const names = ({ files }: Carried) =>
  together(
    files.map(({ name }) => name),
    "files",
  );

async function saveTo(carried: Carried) {
  const folder = await open({ directory: true, title: `Where to save ${names(carried)}` });
  // How it goes is told by the transfers.
  if (folder) await call("transfer", "save", { files: carried.files.map(wanted), folder }, carried.files[0].phone).catch(() => {});
}

/** The button was let go before they were here. */
function tooEarly(fetching: Fetching) {
  const { carried } = fetching;
  const one = carried.files.length === 1;
  if (fetching.isLong) {
    void call("drag", "stop");
    announce({ id: "dragged", icon: FolderDown, title: names(carried), detail: `${one ? "It takes" : "They take"} ${roughly(fetching.rest!)} to come from the phone.`, lasts: LASTS, action: { label: "Save to…", run: () => void saveTo(carried) } });
    return;
  }
  const say = () => {
    const how = fetching.ready ? `${one ? "It is" : "They are"} here now. Drag ${one ? "it" : "them"} again.` : `${one ? "It was" : "They were"} still coming from the phone. Drag ${one ? "it" : "them"} again in a moment.`;
    announce({ id: "dragged", icon: GripVertical, title: names(carried), detail: how, lasts: LASTS });
  };
  say();
  fetching.hears = () => {
    if (fetching.ready) say();
    else if (fetching.failed) dismiss("dragged");
  };
}

/** Escape ends what is dragged, and nothing else hears it. */
function onEscape(signal: AbortSignal, ends: () => void) {
  const pressed = (event: KeyboardEvent) => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopImmediatePropagation();
    ends();
  };
  window.addEventListener("keydown", pressed, { signal, capture: true });
}

/**
 * Follows the pointer with what it took hold of. Inside the window it can be let go of over a folder.
 * Meanwhile the files are fetched, and once they are here the desktop goes on with the drag, so that
 * any other program can take them.
 */
export function carry(press: PointerEvent, what: () => Carried, begins: () => void) {
  const over = new AbortController();
  const { signal } = over;
  let carried: Carried | undefined;
  let mine: Fetching | undefined;
  let [x, y] = [press.clientX, press.clientY];

  /** The pointer has left the window, or cannot go further if that fills the screen. */
  const outside = () => x <= 1 || y <= 1 || x >= innerWidth - 2 || y >= innerHeight - 2;

  const end = () => {
    over.abort();
    delete document.documentElement.dataset.carrying;
    show({ ghost: undefined });
    leave();
  };

  const fetch = (carried: Carried) => {
    if (mine || !carried.files.length) return;
    mine = latest = new Fetching(carried, () => look(carried));
    void mine.run();
  };

  /** How it is, under the pointer. Once they are here, the desktop takes over. */
  const look = (carried: Carried) => {
    if (signal.aborted) return;
    if (mine?.ready) return void handOver(carried, mine);
    const { first, count, files } = carried;
    let says: string | undefined;
    if (mine?.failed) says = "It did not come from the phone";
    else if (mine?.isLong) says = `It takes ${roughly(mine.rest!)} to fetch. Let go to choose a folder for ${files.length === 1 ? "it" : "them"} instead.`;
    else if (mine) says = "Coming from the phone…";
    else if (!files.length && outside()) says = "Folders cannot leave the phone yet";
    show({ ghost: { ...first, count, says, part: mine && !mine.failed ? (mine.part ?? 0) : undefined } });
  };

  const handOver = async (carried: Carried, fetched: Fetching) => {
    end();
    away = carried;
    const out = new AbortController();
    onEscape(out.signal, () => void call("drag", "stop"));
    // It ends with the drag, and fails if the button went up just now.
    await call("drag", "out").catch(() => tooEarly(fetched));
    out.abort();
    setTimeout(() => away === carried && (away = undefined), LATE);
  };

  const move = (event: PointerEvent) => {
    [x, y] = [event.clientX, event.clientY];
    if (!carried) {
      if (Math.hypot(x - press.clientX, y - press.clientY) < MEANT) return;
      carried = what();
      begins();
      onEscape(signal, () => {
        if (mine) void call("drag", "stop");
        end();
      });
      document.documentElement.dataset.carrying = "";
      (press.target as Element).setPointerCapture(press.pointerId);
      dismiss("dragged");
      const size = carried.files.reduce((sum, { size = 0 }) => sum + size, 0);
      if (!carried.paths.length || size <= SMALL) fetch(carried);
      look(carried);
    }
    if (outside()) {
      leave();
      fetch(carried);
      look(carried);
    } else if (carried.paths.length) hover(x, y, { carried });
    place(x, y);
  };

  const up = () => {
    end();
    if (!carried) return;
    const moves = !outside() && letGo(x, y, { carried });
    if (!mine || mine.failed) return;
    if (moves) void call("drag", "stop");
    else if (outside() || mine.isLong) tooEarly(mine);
  };

  window.addEventListener("pointermove", move, { signal });
  window.addEventListener("pointerup", up, { signal });
  window.addEventListener("pointercancel", end, { signal });
}

/** What the pointer holds is this far from it, and at least so far from the edges of the window. */
const BESIDE = 14;
const EDGE = 8;

let ghost: HTMLElement | null = null;
let at = { x: 0, y: 0 };

/** Beside the pointer, or as near to it as the window goes. */
function place(x: number, y: number) {
  at = { x, y };
  if (!ghost) return;
  const { offsetWidth: width, offsetHeight: height } = ghost;
  const left = Math.max(EDGE, Math.min(x + BESIDE, innerWidth - width - EDGE));
  const top = Math.max(EDGE, Math.min(y + BESIDE, innerHeight - height - EDGE));
  ghost.style.transform = `translate(${left}px, ${top}px)`;
}

export function holdGhost(element: HTMLElement | null) {
  ghost = element;
  place(at.x, at.y);
}
