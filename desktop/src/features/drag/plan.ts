import { endingOf, kindOf } from "../viewer/kind.ts";

/** What is told of the files that are fetched while the person drags them. */
export interface Fetched {
  /** Which of them it is, the first one being 0. */
  index: number;
  /** How much of it is here, in bytes. */
  done: number;
}

/** Whether these can go into `folder`: it is not where they are, nor one of them, nor inside one. */
export const mayGoInto = (folder: string, paths: string[]) => paths.length > 0 && paths.every((path) => folder !== path && !folder.startsWith(`${path}/`) && path.slice(0, path.lastIndexOf("/")) !== folder);

/** How much of all of them is here, from 0 to 1. A phone with an older Orither does not say how large they are. */
export function share(sizes: (number | undefined)[], { index, done }: Fetched): number | undefined {
  let [here, all] = [done, 0];
  for (const [at, size] of sizes.entries()) {
    if (size === undefined) return undefined;
    if (at < index) here += size;
    all += size;
  }
  return all > 0 ? Math.min(1, here / all) : undefined;
}

/** How many seconds the rest takes if it goes on like this, `seconds` after `from` was here. It says nothing before it can know. */
export const rest = (part: number | undefined, seconds: number, from = 0) => (part !== undefined && part > from && seconds > 0.7 ? (seconds * (1 - part)) / (part - from) : undefined);

/** That long, in words. */
export function roughly(seconds: number): string {
  if (seconds < 8) return "a few seconds";
  if (seconds < 55) return `about ${Math.ceil(seconds / 10) * 10} seconds`;
  const minutes = Math.round(seconds / 60);
  if (minutes <= 1) return "about a minute";
  if (minutes < 60) return `about ${minutes} minutes`;
  const hours = Math.round(minutes / 60);
  return hours === 1 ? "about an hour" : `about ${hours} hours`;
}

/** What several things are called together. */
export const together = (names: string[], what = "items") => (names.length === 1 ? names[0] : `${names.length} ${what}`);

const nameOf = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;

/** Whether the page of photos would show it: a picture, a video, or a folder, which may have some in it. */
export function isForPhotos(path: string): boolean {
  const name = nameOf(path);
  return endingOf(name) === "" || ["picture", "video"].includes(kindOf({ name, mime: null }));
}

/** What files and folders are called together, by where they are. */
export const called = (paths: string[]) => together(paths.map(nameOf));
