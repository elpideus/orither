// One clock for the page: GSAP's ticker moves the scroll, the triggers and the desk.

import gsap from "gsap";
import { CustomEase } from "gsap/CustomEase";
import { ScrollTrigger } from "gsap/ScrollTrigger";
import Lenis, { type VirtualScrollData } from "lenis";

gsap.registerPlugin(ScrollTrigger, CustomEase);
CustomEase.create("land", "0.16,1,0.3,1");
CustomEase.create("leave", "0.6,0,0.9,0.3");
gsap.defaults({ ease: "land", duration: 0.9 });

export const still = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
export const touch = () => matchMedia("(hover: none)").matches;

let lenis: Lenis | undefined;
let held = false;
let first: ((data: VirtualScrollData) => boolean) | undefined;

export function startClock() {
  if (lenis || still()) return;
  lenis = new Lenis({ lerp: 0.11, anchors: true, virtualScroll: (data) => held || !first?.(data) });
  if (held) lenis.stop();
  lenis.on("scroll", ScrollTrigger.update);
  gsap.ticker.add((time) => lenis?.raf(time * 1000));
  gsap.ticker.lagSmoothing(0);
}

/** Holds the page still, as while the loader runs. */
export const hold = (on: boolean) => ((held = on) ? lenis?.stop() : lenis?.start());
/** Takes the visitor to a place on the page, at a walk. */
export const go = (to: number, duration = 1.8) => (lenis ? lenis.scrollTo(to, { duration, easing: gsap.parseEase("power2.inOut") }) : scrollTo(0, to));
/** Asked about every turn of the wheel and every touch before the page scrolls. If it says yes, it has dealt with it. */
export const guard = (ask: typeof first) => void (first = ask);
/** Where the scroll is on its way to. */
export const scrolling = () => lenis?.targetScroll ?? scrollY;

export { gsap, ScrollTrigger };
