// The few words the page's own scripts say, in its language. `Page.astro` leaves them in the page.
import type { Copy } from "./en";

export type Words = Pick<Copy, "hero" | "footer"> & { calls: Pick<Copy["calls"], "answer" | "hangUp">; download: Pick<Copy["download"], "onPhone" | "elsewhere"> };
export const words = JSON.parse(document.querySelector("[data-words]")!.textContent!) as Words;
export const times = (n: number, never: string, once: string, many: string) => (n === 0 ? never : n === 1 ? once : many.replace("{n}", n.toLocaleString(document.documentElement.lang)));
