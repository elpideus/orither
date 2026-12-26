/* A picture's way between its place in the conversation and the viewer, where it is large. */

import { curve, lasts } from "../../../ui/tokens";

/** The message's picture in the conversation, if the person can see it. */
export function thumbnailOf(id: string): HTMLElement | undefined {
  const picture = document.querySelector<HTMLElement>(`.wa-picture[data-id="${CSS.escape(id)}"]`);
  const view = picture?.closest(".wa-conversation")?.getBoundingClientRect();
  if (!picture || !view) return undefined;
  const { top, bottom } = picture.getBoundingClientRect();
  return bottom > view.top && top < view.bottom ? picture : undefined;
}

/** The large picture as it is once there. Both ends name a cut, or the browser would not go from one to the other. */
export const LANDED: Keyframe = { transform: "none", clipPath: "inset(0px 0px round 6px)" };

/** What makes the large picture look like the small one: moved and shrunk onto it, and cut to its shape. */
export function onto(room: Element, thumbnail: Element): Keyframe {
  const large = room.getBoundingClientRect();
  const small = thumbnail.getBoundingClientRect();
  // The small one is filled, and what stands out of it is cut off.
  const scale = Math.max(small.width / large.width, small.height / large.height);
  const x = small.x + small.width / 2 - (large.x + large.width / 2);
  const y = small.y + small.height / 2 - (large.y + large.height / 2);
  const side = (large.width - small.width / scale) / 2;
  const end = (large.height - small.height / scale) / 2;
  return { transform: `translate(${x}px, ${y}px) scale(${scale})`, clipPath: `inset(${end}px ${side}px round ${5 / scale}px)` };
}

/**
 * Plays one way of the flight, `--move` or `--pop` long, with the small picture out of sight meanwhile.
 * With less motion asked for, the large one only fades where it is.
 */
export function flying(room: HTMLElement, thumbnail: HTMLElement | undefined, frames: Keyframe[], length: "--move" | "--pop", then?: () => void) {
  if (thumbnail) thumbnail.style.visibility = "hidden";
  const leaving = length === "--pop";
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const flight = room.animate(still ? [{ opacity: leaving ? 1 : 0 }, { opacity: leaving ? 0 : 1 }] : frames, {
    duration: lasts(still ? "--pop" : length),
    easing: curve("--ease-out"),
    fill: leaving ? "forwards" : "none",
  });
  const landed = () => {
    if (thumbnail) thumbnail.style.visibility = "";
    then?.();
  };
  flight.finished.then(landed, landed);
}
