import { curve, lasts } from "../../ui/tokens";
import { asIn, type Box } from "./look";

const boxOf = (element: Element): Box => element.getBoundingClientRect();

const WHOLE = { transform: "none", clipPath: "inset(0 round 0)" };

/** Where something is while it is on its way, so that it turns round from there. */
function now(element: Element) {
  const { transform, clipPath } = getComputedStyle(element);
  return { transform, clipPath: clipPath === "none" ? WHOLE.clipPath : clipPath };
}

/** Grows a picture out of its tile into its place. */
export function flyIn(picture: HTMLElement, tile: Element): Animation {
  const round = parseFloat(getComputedStyle(tile).borderRadius) || 0;
  return picture.animate([asIn(boxOf(tile), boxOf(picture), round), WHOLE], { duration: lasts("--large"), easing: curve("--ease-out") });
}

/** Takes it back there, from wherever it is by now. */
export function flyBack(picture: HTMLElement, tile: Element): Animation {
  const from = now(picture);
  picture.getAnimations().forEach((animation) => animation.cancel());
  const round = parseFloat(getComputedStyle(tile).borderRadius) || 0;
  return picture.animate([from, asIn(boxOf(tile), boxOf(picture), round)], { duration: lasts("--move"), easing: curve("--ease-out"), fill: "forwards" });
}

export const fadeIn = (element: Element): Animation => element.animate([{ opacity: 0 }, { opacity: 1 }], { duration: lasts("--pop"), easing: curve("--ease-out") });

export function fadeOut(element: Element): Animation {
  const from = getComputedStyle(element).opacity;
  element.getAnimations().forEach((animation) => animation.cancel());
  return element.animate([{ opacity: from }, { opacity: 0 }], { duration: lasts("--leave"), easing: curve("--ease-out"), fill: "forwards" });
}
