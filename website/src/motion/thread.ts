// The dot after the desk: it goes down the page with the visitor and lands in one place of every chapter.
// A stop is an element with `data-stop="x,y"`, parts of its box, or `data-stop-tall` for another place in a view
// that is higher than wide; `data-size` is how big the dot gets there, and `data-lane` has it come down the margin.

import { gsap, ScrollTrigger, still } from "./clock";
import { play } from "./sound";

interface Stop { at: HTMLElement; x: number; y: number; size: number; tint: string; arrive: number; leave: number }

const mix = (a: number, b: number, t: number) => a + (b - a) * t;
const ease = gsap.parseEase("power2.inOut");

export function thread() {
  if (still() || document.documentElement.hasAttribute("data-still")) return;
  const stops: Stop[] = [...document.querySelectorAll<HTMLElement>("[data-stop]")].map((at) => {
    return { at, x: 0.5, y: 0.5, size: Number(at.dataset.size) || 0, tint: at.dataset.tint ?? "green", arrive: 0, leave: 0 };
  });
  if (stops.length < 2) return;
  const [glow, dot, ring] = ["glow", "dot", "ring"].map((name) => document.body.appendChild(Object.assign(document.createElement("i"), { className: `thread ${name}`, ariaHidden: "true" })));
  document.documentElement.toggleAttribute("data-thread", true);

  const measure = () => {
    const end = ScrollTrigger.maxScroll(window);
    const tall = innerHeight > innerWidth;
    stops.forEach((stop, i) => {
      const place = (tall && stop.at.dataset.stopTall) || stop.at.dataset.stop;
      [stop.x = 0.5, stop.y = 0.5] = place ? place.split(",").map(Number) : [];
      const { top, height } = stop.at.getBoundingClientRect();
      const y = top + scrollY + height * stop.y;
      stop.arrive = Math.min(y - innerHeight * 0.66, end - 8);
      stop.leave = Math.max(stop.arrive + 1, y - innerHeight * 0.36);
      if (i && stop.arrive < stops[i - 1].leave) stops[i - 1].leave = stop.arrive - 1;
    });
    // The first is where the desk's light went in. The desk is pinned, so its place is where the story ends.
    // On the other pages it is there from the start.
    const story = document.querySelector<HTMLElement>("[data-story]");
    stops[0].arrive = story ? story.offsetTop + story.offsetHeight - innerHeight : 0;
    stops[0].leave = stops[0].arrive + innerHeight * 0.25;
  };
  ScrollTrigger.addEventListener("refresh", measure);
  measure();

  const size = (stop: Stop) => (stop.at.dataset.size === "fit" ? stop.at.getBoundingClientRect().width : stop.size);
  const place = ({ at, x, y }: Stop) => {
    const box = at.getBoundingClientRect();
    return { x: box.left + box.width * x, y: box.top + box.height * y };
  };
  const colours = getComputedStyle(document.documentElement);
  let landed = -1;
  let tint = "";
  let now = { x: 0, y: 0, size: 14 };
  gsap.ticker.add(() => {
    const y = scrollY;
    const on = y >= stops[0].arrive;
    for (const one of [glow, dot]) one.toggleAttribute("data-on", on);
    if (!on) return void (landed = -1);
    let i = stops.length - 1;
    while (i > 0 && y < stops[i].arrive) i--;
    const next = stops[i + 1];
    const t = next ? ease(gsap.utils.clamp(0, 1, (y - stops[i].leave) / (next.arrive - stops[i].leave))) : 0;
    const from = place(stops[i]);
    const to = next && t ? place(next) : from;
    // It swings out on its way, as something thrown does.
    const swing = Math.sin(t * Math.PI);
    const big = Math.max(mix(size(stops[i]), next ? size(next) : size(stops[i]), t), swing * 16);
    // On a phone, and where the page is all words, it keeps to the margin.
    const [tall, read] = [innerHeight > innerWidth, !document.querySelector("[data-story]")];
    const margin = tall || read || (next && "lane" in next.at.dataset) ? Math.min(1, swing * 2.2) : 0;
    const want = { x: mix(mix(from.x, to.x, t) + swing * (to.x > from.x ? -0.05 : 0.05) * innerWidth, tall ? innerWidth - 9 : read ? 22 : innerWidth - 24, margin), y: mix(from.y, to.y, t), size: big };
    const follow = t ? 0.24 : 0.5;
    now = Math.abs(now.y - want.y) > innerHeight ? want : { x: mix(now.x, want.x, follow), y: t ? mix(now.y, want.y, follow) : want.y, size: mix(now.size, want.size, follow) };
    dot.style.transform = `translate(${now.x}px, ${now.y}px) scale(${now.size / 14})`;
    glow.style.transform = `translate(${now.x}px, ${now.y}px)`;
    const colour = (t > 0.6 && next ? next : stops[i]).tint;
    if (colour !== tint) glow.style.setProperty("--tint", colours.getPropertyValue(`--${(tint = colour)}`));
    const here = t ? -1 : i;
    if (here === landed) return;
    stops[landed]?.at.removeAttribute("data-landed");
    if (here > 0) {
      stops[here].at.setAttribute("data-landed", "");
      play("land", 1, 0.86 + (here % 5) * 0.07);
      gsap.fromTo(ring, { x: from.x, y: from.y, scale: 0.4, opacity: 0.9 }, { scale: 3.4, opacity: 0, duration: 1, overwrite: true });
    }
    landed = here;
  });
}
