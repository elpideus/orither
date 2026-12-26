import { Check, TriangleAlert } from "lucide-react";
import { useEffect, useRef } from "react";

import { announce } from "../../core/island";
import { call, focusedId } from "../../core/link";
import type { Root } from "../files/send";
import { type Carried, show } from "./look";
import { called, isForPhotos, mayGoInto } from "./plan";

const DOWNLOADS = "Download";
/** Where the phone keeps pictures that come from this computer, which its own gallery shows as an album. */
const PICTURES = "Pictures/Orither";

/** What a page of photos is for something that comes from this computer. */
export const photosPlace = { "data-drop": PICTURES, "data-drop-name": "Photos, in the album Orither" };

/** Something that can be let go of over the window: files of this computer, or things of the phone. */
export type Loose = { paths: string[] } | { carried: Carried };

/** Where something can go: an element with `data-drop`, which is a folder on the phone, and `data-drop-name`. */
interface Place {
  element: Element;
  /** Its whole path, or what it is called on every phone. */
  folder: string;
  name: string;
}

/** The phone in focus, and whether the page has its own way with files, as WhatsApp's has. */
export const now = { online: false, phone: "Your phone", aside: false };

const downloads = () => ({ folder: DOWNLOADS, name: `Download on ${now.phone}` });

/** What goes where: only pictures and videos show in Photos, so the rest of what is let go of there goes to Download. */
function parted(paths: string[], place: Omit<Place, "element">): { paths: string[]; to: Omit<Place, "element"> }[] {
  if (place.folder !== PICTURES) return [{ paths, to: place }];
  return [
    { paths: paths.filter(isForPhotos), to: place },
    { paths: paths.filter((path) => !isForPhotos(path)), to: downloads() },
  ].filter(({ paths }) => paths.length > 0);
}

function placeAt(x: number, y: number, loose: Loose): Place | undefined {
  const element = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-drop]");
  const place = element && { element, folder: element.dataset.drop!, name: element.dataset.dropName! };
  if ("carried" in loose) return place?.folder.startsWith("/") && mayGoInto(place.folder, loose.carried.paths) ? place : undefined;
  if (now.aside) return undefined;
  return place || { element: document.documentElement, ...downloads() };
}

const wordsFor = (loose: Loose, place: Place) =>
  "carried" in loose
    ? `Move ${loose.carried.count === 1 ? loose.carried.first.name : `${loose.carried.count} items`} to ${place.name}`
    : `Send ${parted(loose.paths, place)
        .map(({ paths, to }) => `${called(paths)} to ${to.name}`)
        .join(", and ")}`;

/** This near to an edge of a list it scrolls, faster the nearer the pointer is. */
const EDGE = 48;
/** In pixels for each millisecond. */
const FASTEST = 0.9;

let over: { x: number; y: number; loose: Loose; frame: number; time: number } | undefined;

function follow(time: number) {
  if (!over) return;
  const { x, y, loose } = over;
  const list = document.elementFromPoint(x, y)?.closest(".collection");
  if (list && over.time) {
    const { top, bottom } = list.getBoundingClientRect();
    const near = y < top + EDGE ? (y - top) / EDGE - 1 : y > bottom - EDGE ? 1 - (bottom - y) / EDGE : 0;
    if (near) list.scrollTop += near * FASTEST * (time - over.time);
  }
  const place = placeAt(x, y, loose);
  if (place) {
    const { left, top, width, height } = place.element.getBoundingClientRect();
    show({ target: { box: { left, top, width, height }, says: now.online ? wordsFor(loose, place) : `${now.phone} is not connected`, not: !now.online } });
  } else show({ target: undefined });
  over.time = time;
  over.frame = requestAnimationFrame(follow);
}

/** Something is held over this point of the page: the place it would go to shows, and a list scrolls at its edges. */
export function hover(x: number, y: number, loose: Loose) {
  if (over) Object.assign(over, { x, y, loose });
  else over = { x, y, loose, time: 0, frame: requestAnimationFrame(follow) };
}

export function leave() {
  if (over) cancelAnimationFrame(over.frame);
  over = undefined;
  show({ target: undefined });
}

/** It is let go of there. It says whether that was a place for it. */
export function letGo(x: number, y: number, loose: Loose): boolean {
  const place = placeAt(x, y, loose);
  leave();
  if (!place || !now.online) return false;
  if ("carried" in loose) void move(loose.carried.paths, place);
  // How a transfer goes is told by the transfers.
  else void send(loose.paths, place).catch(() => {});
  return true;
}

const landed = new Set<() => void>();
const tell = () => landed.forEach((hear) => hear());

/** Runs `again` once a drag has put something somewhere on the phone. */
export function useLanded(again: () => void) {
  const latest = useRef(again);
  latest.current = again;
  useEffect(() => {
    const hear = () => latest.current();
    landed.add(hear);
    return () => void landed.delete(hear);
  }, []);
}

const LASTS = 6_000;
/** What went wrong, and what can be undone, stays longer. */
const STAYS = 10_000;

/** Where such a place is on this phone. The album is made if it is not there yet, which an older Orither cannot do. */
async function found({ folder, name }: Omit<Place, "element">, phone?: string): Promise<{ folder: string; name: string }> {
  if (folder.startsWith("/")) return { folder, name };
  const [{ path }] = await call<Root[]>("files", "roots", {}, phone);
  const download = { ...downloads(), folder: `${path}/${DOWNLOADS}` };
  if (folder !== PICTURES) return download;
  try {
    let at = path;
    for (const name of folder.split("/")) at = await call<string>("files", "make", { folder: at, name }, phone);
    return { folder: at, name };
  } catch {
    return download;
  }
}

async function send(files: string[], place: Place) {
  const phone = focusedId();
  const said: string[] = [];
  try {
    for (const { paths, to } of parted(files, place)) {
      const { folder, name } = await found(to, phone);
      await call("transfer", "upload", { files: paths, folder }, phone);
      said.push(`${called(paths)} ${paths.length === 1 ? "is" : "are"} in ${name}.`);
    }
    announce({ id: "sent", icon: Check, title: "Sent", detail: said.join(" "), lasts: LASTS });
  } finally {
    tell();
  }
}

/** Moves them one after the other. A hand slips easily, so for a while they can go back with a click. */
async function move(paths: string[], { folder, name }: Place) {
  const phone = focusedId();
  const moved: { now: string; before: string }[] = [];
  let problem: string | undefined;
  for (const before of paths) {
    try {
      moved.push({ before, now: await call<string>("files", "move", { path: before, folder }, phone) });
    } catch (error) {
      problem ??= String(error).includes("has no method") ? "Orither on your phone is too old for this. Update it there first." : String(error);
    }
  }
  tell();
  if (problem) announce({ id: "problem", icon: TriangleAlert, title: moved.length ? `Only ${moved.length} of ${paths.length} were moved` : "That was not moved", detail: problem, tone: "problem", lasts: STAYS });
  if (moved.length) announce({ id: "moved", icon: Check, title: `Moved to ${name}`, detail: called(paths), lasts: STAYS, action: { label: "Undo", run: () => void moveBack(moved, phone) } });
}

async function moveBack(moved: { now: string; before: string }[], phone?: string) {
  let problem: string | undefined;
  for (const { now, before } of moved) {
    const at = before.lastIndexOf("/");
    await call("files", "move", { path: now, folder: before.slice(0, at), name: before.slice(at + 1) }, phone).catch((error: unknown) => (problem ??= String(error)));
  }
  tell();
  announce(problem ? { id: "moved", icon: TriangleAlert, title: "Not everything went back", detail: problem, tone: "problem", lasts: STAYS } : { id: "moved", icon: Check, title: "Moved back", lasts: LASTS });
}
