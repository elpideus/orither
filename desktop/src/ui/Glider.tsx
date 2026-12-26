import { useLayoutEffect, useRef } from "react";

/**
 * The fill and the accent's bar under what is chosen in a list, which glide to what is chosen next.
 * It goes first in the list, which is positioned; `on` is what is chosen, by any name.
 */
export function Glider({ on }: { on: string }) {
  const mark = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    const element = mark.current!;
    const chosen = element.parentElement!.querySelector<HTMLElement>(':scope > :is([aria-current="page"], [aria-selected="true"])');
    element.hidden = !chosen;
    if (!chosen) return;
    element.style.height = `${chosen.offsetHeight}px`;
    element.style.transform = `translateY(${chosen.offsetTop}px)`;
    // It is there at once the first time.
    if (element.dataset.glides) return;
    element.getBoundingClientRect();
    element.dataset.glides = "true";
  }, [on]);
  return <span ref={mark} className="glider" aria-hidden="true" />;
}
