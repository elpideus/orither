import { useEffect, useRef, useState, type RefObject } from "react";

import { Keys } from "./kit";

/** How long the pointer rests on a thing before its name comes, in ms. Beside one that shows, the next one's comes at once. */
const RESTS = 350;

interface Tip {
  name: string;
  keys?: string;
  /** The middle of what it names, from the top of the sidebar. */
  y: number;
  /** Whether it comes from another one's place, and glides from there. */
  glides: boolean;
}

/** The names of the sidebar's icons, beside whichever the pointer or the keyboard is on. For the eye only: the buttons have their names. */
export function Tips({ inside }: { inside: RefObject<HTMLElement | null> }) {
  const [tip, setTip] = useState<Tip>();
  const [on, setOn] = useState(false);
  const shows = useRef(false);
  shows.current = on;
  useEffect(() => {
    const root = inside.current!;
    let timer: ReturnType<typeof setTimeout>;
    let under: HTMLElement | null = null;
    const hide = () => {
      clearTimeout(timer);
      under = null;
      setOn(false);
    };
    const show = (thing: HTMLElement, after: number) => {
      if (thing === under) return;
      under = thing;
      clearTimeout(timer);
      // WhatsApp Web is drawn over the window, and over this. The desktop's own tips are over both.
      const covered = document.querySelector(".whatsapp-web");
      if (covered) return void (thing.title = thing.dataset.tip!);
      thing.removeAttribute("title");
      timer = setTimeout(
        () => {
          const box = thing.getBoundingClientRect();
          setTip({ name: thing.dataset.tip!, keys: thing.dataset.keys, y: box.top + box.height / 2 - root.getBoundingClientRect().top, glides: shows.current });
          setOn(true);
        },
        shows.current ? 0 : after,
      );
    };
    const thingAt = (target: EventTarget | null) => (target as Element | null)?.closest<HTMLElement>("[data-tip]") ?? null;
    const over = (event: PointerEvent) => {
      const thing = thingAt(event.target);
      if (thing && event.pointerType !== "touch") show(thing, RESTS);
    };
    const focus = (event: FocusEvent) => {
      const thing = thingAt(event.target);
      if (thing?.matches(":focus-visible")) show(thing, 0);
    };
    const blur = (event: FocusEvent) => void (under && under === thingAt(event.target) && hide());
    // Whoever presses knows what it is. The same thing says nothing again until the pointer was elsewhere.
    const press = (event: Event) => {
      hide();
      under = thingAt(event.target);
    };
    root.addEventListener("pointerover", over);
    root.addEventListener("pointerleave", hide);
    root.addEventListener("pointerdown", press);
    root.addEventListener("focusin", focus);
    root.addEventListener("focusout", blur);
    return () => {
      clearTimeout(timer);
      root.removeEventListener("pointerover", over);
      root.removeEventListener("pointerleave", hide);
      root.removeEventListener("pointerdown", press);
      root.removeEventListener("focusin", focus);
      root.removeEventListener("focusout", blur);
      for (const thing of root.querySelectorAll("[data-tip][title]")) thing.removeAttribute("title");
    };
  }, [inside]);
  return (
    <div className="side-tip" data-on={on} data-glides={tip?.glides} aria-hidden="true" style={{ transform: `translateY(${tip?.y ?? 0}px)` }}>
      <span>
        {tip?.name}
        {tip?.keys && <Keys>{tip.keys}</Keys>}
      </span>
    </div>
  );
}
