import type { Transition } from "motion/react";

/**
 * What `ui/motion.css` says, for what is moved by code: lists that close a gap, and what leaves them.
 * The numbers are the same there. Anything that can be done in CSS is done there.
 */
export const ease = {
  /** Things arriving or leaving: fast start, so the response feels immediate. */
  out: [0.23, 1, 0.32, 1],
  /** Things already on screen moving or resizing. */
  inOut: [0.77, 0, 0.175, 1],
} as const;

export const spring = {
  /** Anything that can be interrupted and turned around, such as a list closing a gap. */
  glide: { type: "spring", duration: 0.3, bounce: 0 },
  /** A phone reaching its orbit, once, when it is linked. */
  settle: { type: "spring", duration: 0.9, bounce: 0.18 },
} satisfies Record<string, Transition>;

export const timing = {
  /** Something coming in, `--pop`. */
  pop: { duration: 0.18, ease: ease.out },
  /** Something leaving, `--leave`. */
  popOut: { duration: 0.12, ease: ease.out },
} satisfies Record<string, Transition>;

/**
 * A row of a list that changes: it comes from above where new things come on top, goes to the side it
 * can be sent to, and the others close the gap. Rows that come together come one after another.
 */
export const listed = (index = 0) =>
  ({
    layout: "position",
    initial: { opacity: 0, y: -6 },
    animate: { opacity: 1, y: 0, transition: { ...timing.pop, delay: Math.min(index, 7) * 0.024 } },
    exit: { opacity: 0, x: 16, transition: timing.popOut },
    transition: spring.glide,
  }) as const;
