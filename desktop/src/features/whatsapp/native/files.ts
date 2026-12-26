import { useCallback, useEffect, useRef, useSyncExternalStore, type RefObject } from "react";

import { call, media } from "../../../core/link";
import { fileOf, type Message } from "../client";

/** WebView2 plays from Orither's own address and from memory. The browser engine on Linux plays neither well, and is
 * given an address on this computer for each sound and video, good until the page is done with it. */
const PLAYS_FROM_HERE = navigator.userAgent.includes("Windows");

export const UNPLAYABLE = "Orither cannot play this kind of file.";
export const UNSHOWABLE = "Orither cannot show this kind of picture.";
/** Whether a phone has the file but does not let Orither look, in the words of `native/files.rs`. */
export const needsFiles = (why: string) => why.includes("Turn on Files for your phone");
/** Whether another app may manage what Orither does not, for this reason. */
export const forAnotherApp = (why: string) => [UNPLAYABLE, UNSHOWABLE].includes(why);
/** Why a player did not start. One stopped before it got going, as when another starts, has no fault to tell. */
export const whyNot = (error: unknown) => (typeof error === "string" ? error : (error as Error)?.name === "AbortError" ? undefined : UNPLAYABLE);

/** Where a message's file is: on its way, on this computer, or nowhere, and why. */
type Held = { state: "fetching" | "here" } | { state: "failed"; why: string };

const held = new Map<string, Held>();
const coming = new Map<string, Promise<void>>();
const listeners = new Set<() => void>();

const keyOf = (chat: string, { id, media }: Message) => `${chat}/${id}${media?.better ? "/better" : ""}`;

function hold(key: string, now: Held) {
  held.set(key, now);
  listeners.forEach((notify) => notify());
}

function subscribe(notify: () => void) {
  listeners.add(notify);
  return () => void listeners.delete(notify);
}

/** Has the computer fetch a message's file. One that failed is fetched again only when asked for by the person. */
export function fetchFile(chat: string, message: Message): Promise<void> {
  const key = keyOf(chat, message);
  const known = coming.get(key);
  if (known) return known;
  hold(key, { state: "fetching" });
  const fetching = call("whatsapp", "fetch", { chat, id: message.id }).then(
    () => hold(key, { state: "here" }),
    (error) => {
      coming.delete(key);
      hold(key, { state: "failed", why: String(error) });
      throw error;
    },
  );
  coming.set(key, fetching);
  return fetching;
}

/** After a lost connection, what could not be fetched may come now. */
export function forgetFailures() {
  for (const [key, { state }] of held) if (state === "failed") held.delete(key);
  listeners.forEach((notify) => notify());
}

export interface Fetched {
  held: Held | undefined;
  fetch: () => void;
}

export function useFile(chat: string, message: Message): Fetched {
  const key = keyOf(chat, message);
  const now = useSyncExternalStore(subscribe, () => held.get(key));
  return { held: now, fetch: useCallback(() => void fetchFile(chat, message).catch(() => {}), [key]) };
}

let played = false;

/** Lets the page draw that it is busy: readying the first sound or video of a run can hold it up for seconds. */
async function beforeTheFirst() {
  if (played) return;
  played = true;
  // A page out of sight draws nothing, and is not waited for.
  await Promise.race([new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))), new Promise((done) => setTimeout(done, 200))]);
}

async function opened(what: { chat: string; id: string } | { token: string }): Promise<string> {
  const { address } = await call<{ address: string }>("whatsapp", "play", what);
  await beforeTheFirst();
  return address;
}

/** The address a message's sound or video plays from. Whoever asks says when done with it. */
export async function playable(chat: string, message: Message): Promise<string> {
  await fetchFile(chat, message);
  return PLAYS_FROM_HERE ? fileOf(chat, message) : opened({ chat, id: message.id });
}

/** The same, of a video about to be sent. */
export async function playableToSend(token: string): Promise<string> {
  if (!PLAYS_FROM_HERE) return opened({ token });
  const answer = await fetch(media.url("whatsapp", "attached", { token }));
  return URL.createObjectURL(await answer.blob());
}

/** Ends a player, sound and all, and has the engine give back what it took. */
export function end(player: HTMLMediaElement) {
  player.pause();
  player.removeAttribute("src");
  player.load();
}

/** Holds a player for as long as it is on the page. One only taken off it would sound on, and keep its memory until the
 * engine clears it away. */
export function usePlayer<Player extends HTMLMediaElement>() {
  const player = useRef<Player>(null);
  const hold = useCallback((element: Player | null) => {
    if (!element) return;
    player.current = element;
    return () => {
      player.current = null;
      end(element);
    };
  }, []);
  return { player, hold };
}

/** Lets go of an address to play from: it leads nowhere from now on. */
export function doneWith(address: string) {
  if (address.startsWith("blob:")) URL.revokeObjectURL(address);
  else if (!PLAYS_FROM_HERE) void call("whatsapp", "stop", { address }).catch(() => {});
}

const near = new Map<Element, () => void>();
let watcher: IntersectionObserver | undefined;

/** Runs `then` once, when the element is on screen or about to be. */
export function useNear(element: RefObject<Element | null>, wanted: boolean, then: () => void) {
  const latest = useRef(then);
  latest.current = then;
  useEffect(() => {
    const watched = element.current;
    if (!watched || !wanted) return;
    watcher ??= new IntersectionObserver(
      (seen) => {
        for (const { isIntersecting, target } of seen) {
          if (!isIntersecting) continue;
          watcher?.unobserve(target);
          near.get(target)?.();
          near.delete(target);
        }
      },
      { rootMargin: "500px 0px" },
    );
    near.set(watched, () => latest.current());
    watcher.observe(watched);
    return () => {
      near.delete(watched);
      watcher?.unobserve(watched);
    };
  }, [element, wanted]);
}

/** A file chosen, pasted, dropped or recorded, as the computer holds it to send. */
export interface Attached {
  token: string;
  name: string;
  size: number;
  kind: "image" | "video" | "audio" | "document" | "voice";
  mime: string;
  seconds: number | null;
  waveform: string | null;
}

/** What goes with a picture or a video: how large it is, and a tiny one to show before it comes. */
export interface Measured {
  width?: number;
  height?: number;
  seconds?: number;
  thumb?: string;
}

/** The longest side of a picture as WhatsApp sends it in its better quality. */
const LARGEST_SIDE = 2_560;
const THUMB_SIDE = 96;

const base64 = (address: string) => address.slice(address.indexOf(",") + 1);

function drawn(source: CanvasImageSource, width: number, height: number, side: number, quality: number): string {
  const scale = Math.min(1, side / Math.max(width, height));
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(width * scale));
  canvas.height = Math.max(1, Math.round(height * scale));
  const paint = canvas.getContext("2d");
  if (!paint) return "";
  // JPEG has no see-through.
  paint.fillStyle = "#fff";
  paint.fillRect(0, 0, canvas.width, canvas.height);
  paint.drawImage(source, 0, 0, canvas.width, canvas.height);
  return base64(canvas.toDataURL("image/jpeg", quality));
}

function loaded(address: string): Promise<HTMLImageElement> {
  const image = new Image();
  image.src = address;
  return image.decode().then(() => image);
}

/** A picture made ready as WhatsApp's own apps do: turned upright, no larger than it needs to be, a JPEG, with none of the camera's notes. */
export async function madeReady(address: string, name: string): Promise<{ file: Attached; measured: Measured }> {
  const image = await loaded(address);
  const { naturalWidth: width, naturalHeight: height } = image;
  const scale = Math.min(1, LARGEST_SIDE / Math.max(width, height));
  const data = drawn(image, width, height, LARGEST_SIDE, 0.86);
  const { files } = await call<{ files: Attached[] }>("whatsapp", "attach", { data, name: `${name.replace(/\.[^.]+$/, "")}.jpg` });
  return { file: files[0], measured: { width: Math.round(width * scale), height: Math.round(height * scale), thumb: drawn(image, width, height, THUMB_SIDE, 0.6) } };
}

/** The size, the length and a first picture of a video. Nothing, for one this computer cannot play. */
export function measuredVideo(address: string): Promise<Measured> {
  const video = document.createElement("video");
  video.muted = true;
  video.preload = "auto";
  // A picture may only be drawn of a video that the page may read as well.
  video.crossOrigin = "anonymous";
  return new Promise<Measured>((done) => {
    const give = (measured: Measured) => {
      end(video);
      done(measured);
    };
    const timer = setTimeout(() => give({}), 6_000);
    video.onerror = () => {
      clearTimeout(timer);
      give({});
    };
    video.onloadeddata = () => {
      clearTimeout(timer);
      const { videoWidth: width, videoHeight: height, duration } = video;
      if (!width) return give({});
      give({ width, height, seconds: Math.round(duration) || undefined, thumb: drawn(video, width, height, THUMB_SIDE, 0.6) });
    };
    video.src = address;
  });
}
