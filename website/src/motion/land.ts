// How things arrive on the page: they come from where the light came from, and settle. Until then they are only
// see-through, not hidden: the keyboard and a screen reader find them all the same.

import { gsap, ScrollTrigger, still } from "./clock";

export function land(root: ParentNode = document) {
  if (still()) return;
  for (const at of root.querySelectorAll<HTMLElement>("[data-land]")) {
    const y = Number(at.dataset.land) || 48;
    gsap.from(at, { y, opacity: 0, duration: 1.1, scrollTrigger: { trigger: at, start: "top 86%", once: true } });
  }
  for (const at of root.querySelectorAll<HTMLElement>("[data-drift]"))
    gsap.fromTo(at, { yPercent: Number(at.dataset.drift) }, { yPercent: -Number(at.dataset.drift), ease: "none", scrollTrigger: { trigger: at.closest("section"), start: "top bottom", end: "bottom top", scrub: 0.5 } });
}

export { gsap, ScrollTrigger, still };
