// A stretch of the page that is walked, not scrolled: one turn of the wheel, one swipe or one key goes to the next stop.
// After its last stop the page scrolls as any other.

import { gsap, guard, go, scrolling } from "./clock";

const PACE = 0.95;
/** A wheel that has been silent this long is a new turn of it. A touchpad goes on by itself for a while after the fingers leave. */
const SILENCE = 0.14;
const SWIPE = 26;

/** `stops` are places on the page, from the top down. `letGo` runs as a swipe turns out to be one. */
export function walk(stops: () => number[], letGo: () => void) {
  let busyTill = 0;
  // The turn of the wheel that is being answered: what follows of it is not another.
  let spent = false;
  let last = { time: 0, size: 0 };
  let finger = { from: 0, spent: false, ours: false };
  const now = () => performance.now() / 1000;

  function to(y: number, pace = PACE) {
    busyTill = now() + pace;
    go(y, pace);
  }
  /** Goes one stop up or down. False if that is not ours to do: the page then scrolls by itself. */
  function step(down: boolean, reach = 0) {
    const all = stops();
    const [y, end] = [scrollY, all[all.length - 1]];
    if (y > end + 2) {
      // Coming back up, it stops at the last stop first.
      if (down || scrolling() - reach > end) return false;
      to(end, 0.6);
      return true;
    }
    if (down && y > end - 2) return false;
    const next = down ? all.find((stop) => stop > y + 2) : all.findLast((stop) => stop < y - 2);
    if (next === undefined) return false;
    to(next);
    return true;
  }

  guard(({ deltaY, event }) => {
    if (event.type === "wheel") {
      if ((event as WheelEvent).ctrlKey || !deltaY) return false;
      const time = now();
      const size = Math.abs(deltaY);
      // A mouse's wheel says the same size every time; what a touchpad adds by itself gets smaller and smaller.
      const anew = time - last.time > SILENCE || size > last.size * 1.6 || (size >= 40 && size >= last.size);
      last = { time, size };
      if (time < busyTill) spent = true;
      else if (anew) spent = false;
      if (!spent) {
        if (!step(deltaY > 0, size)) return false;
        spent = true;
      }
      event.preventDefault();
      return true;
    }
    if (event.type === "touchstart") {
      finger = { from: (event as TouchEvent).touches[0].clientY, spent: now() < busyTill, ours: false };
      return false;
    }
    if (event.type === "touchmove") {
      if ((event as TouchEvent).touches.length > 1) return false;
      const all = stops();
      const gone = finger.from - (event as TouchEvent).touches[0].clientY;
      const end = all[all.length - 1];
      // The first move decides whose the swipe is: once the browser scrolls, it cannot be taken back.
      if (!finger.ours && !(scrollY < end - 2 || (scrollY <= end + 2 && gone < 0))) return false;
      if (!event.cancelable) return false;
      finger.ours = true;
      event.preventDefault();
      if (!finger.spent && Math.abs(gone) > SWIPE) {
        finger.spent = true;
        letGo();
        step(gone > 0);
      }
      return true;
    }
    // The finger leaving is part of the swipe: taken for a scroll, it would stop the walk.
    return finger.ours;
  });

  addEventListener("keydown", (event) => {
    const down = event.key === "ArrowDown" || event.key === "PageDown" || (event.key === " " && !event.shiftKey);
    const up = event.key === "ArrowUp" || event.key === "PageUp" || (event.key === " " && event.shiftKey);
    if ((!down && !up) || event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.target instanceof Element && event.target.closest(event.key === " " ? "a, button, input, select, textarea, summary, video, [data-gate]" : "input, select, textarea, video, [data-gate]")) return;
    if (scrollY > stops().at(-1)! + 2) return;
    if (now() < busyTill || step(down)) event.preventDefault();
  });

  // However else it was scrolled, by its bar or by a flick from further down, it comes to rest at a stop.
  let [y, still] = [scrollY, 0];
  gsap.ticker.add((_, delta) => {
    still = scrollY === y ? still + delta / 1000 : 0;
    y = scrollY;
    if (still < 0.3 || now() < busyTill) return;
    const all = stops();
    if (y >= all[all.length - 1] || all.some((stop) => Math.abs(stop - y) <= 2)) return;
    to(all.reduce((best, stop) => (Math.abs(stop - y) < Math.abs(best - y) ? stop : best)), 0.6);
  });
  return { next: () => step(true) };
}
