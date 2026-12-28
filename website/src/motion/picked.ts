// How often the visitor picked the phone up. It lasts as long as the visit and never leaves the browser.

const KEY = "picked";
const heard = new Set<(times: number) => void>();

const read = () => {
  try { return Number(sessionStorage.getItem(KEY)) || 0; } catch { return 0; }
};
let times = typeof window === "undefined" ? 0 : read();

export const picked = () => times;
export function pickUp() {
  times += 1;
  try { sessionStorage.setItem(KEY, String(times)); } catch { /* A private window may refuse: the count then lasts as long as the page. */ }
  for (const tell of heard) tell(times);
}
export function onPicked(tell: (times: number) => void) {
  heard.add(tell);
  tell(times);
  return () => void heard.delete(tell);
}
