import { AnimatePresence, motion } from "motion/react";
import { useEffect, useRef, type ReactNode } from "react";

import { timing } from "../core/motion";

const WAY = 0.55;

/**
 * Something short that changes while one looks at it, as a count or how a phone is reached: the new
 * one comes where the old one goes. A number that grew comes from below, and one that shrank from above.
 */
export function Changes({ to, children = to }: { to: string | number; /** How it is written, if not as it is. */ children?: ReactNode }) {
  const last = useRef(to);
  const way = typeof to === "number" && typeof last.current === "number" && to < last.current ? -WAY : WAY;
  useEffect(() => void (last.current = to), [to]);
  return (
    <span className="changes">
      <AnimatePresence initial={false} mode="popLayout" custom={way}>
        <motion.span
          key={to}
          custom={way}
          variants={{ from: (way: number) => ({ opacity: 0, y: `${way * 100}%` }), here: { opacity: 1, y: 0, transition: timing.pop }, gone: (way: number) => ({ opacity: 0, y: `${way * -100}%`, transition: timing.popOut }) }}
          initial="from"
          animate="here"
          exit="gone"
        >
          {children}
        </motion.span>
      </AnimatePresence>
    </span>
  );
}
