import type { SyntheticEvent } from "react";

/**
 * For a picture that comes later than what it is on, `<img {...late}>`: it fades in over its place. One that
 * the page had already is there at once, as when a list is scrolled back.
 */
export const late = {
  ref: (image: HTMLImageElement | null) => {
    if (image && !image.complete) image.dataset.late = "coming";
  },
  onLoad: ({ currentTarget: image }: SyntheticEvent<HTMLImageElement>) => {
    if (image.dataset.late) image.dataset.late = "here";
  },
};
