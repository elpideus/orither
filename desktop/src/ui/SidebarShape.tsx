import type { LucideIcon } from "lucide-react";
import { useCallback, useId, useLayoutEffect, useRef, type RefObject } from "react";

import { BUMP, EDGE, FRONT, ICON_AT, liftOf, markOf, NARROW, narrowness, outline, REAR, Weight, WIDE, type Look } from "./rail";

const ICON = 17;
const calm = matchMedia("(prefers-reduced-motion: reduce)");

interface Parts {
  aside: RefObject<HTMLElement | null>;
  /** What the sidebar's buttons are in. It is as wide with names as without, and shows as far as the edge is. */
  inside: RefObject<HTMLElement | null>;
  /** What is beside the sidebar, and goes along with its edge. */
  stage: RefObject<HTMLElement | null>;
}

/**
 * Draws the sidebar: its outline, which bulges at the page shown while there are only icons, and the
 * accent's mark, a bar beside a name that becomes the disc in the bulge. Both are on springs, as in the
 * phone's app, so they can be sent elsewhere at any moment. Nothing is laid out while they move: the
 * buttons stay where they are, and the page beside them is laid out once and then slides.
 *
 * Buttons that lead to a page have its id as `data-page`, and their icon in a `.nav-icon`.
 */
export function useSidebarShape({ aside, inside, stage }: Parts, rail: boolean, page: string, icons: { id: string; icon: LucideIcon }[]) {
  const clip = useId();
  const under = useRef<SVGSVGElement>(null);
  const over = useRef<SVGSVGElement>(null);
  const state = useRef<{ width: Weight; upper: Weight; lower: Weight; shown: Weight; height: number; target?: number; down: boolean; rail: boolean; frame: number; seen: number; places: { y: number; pitch: number; icon: HTMLElement; lit: SVGGElement }[] }>(undefined);

  const draw = useCallback(() => {
    const now = state.current;
    if (!now || !under.current || !over.current || !inside.current) return;
    const { upper, lower, width, shown, height, places } = now;
    const look: Look = { width: width.at, height, from: Math.min(upper.at, lower.at), to: Math.max(upper.at, lower.at), shown: shown.at };
    const set = (element: Element, values: Record<string, number | string>) => {
      for (const [name, value] of Object.entries(values)) element.setAttribute(name, String(value));
    };
    const [path, lit] = under.current.children;
    const [disc, group] = [over.current.querySelector("clipPath > rect")!, over.current.querySelector("g > rect")!];
    set(path, { d: outline(look) });
    set(lit, { x: 7, y: (look.from + look.to) / 2 - 18, width: Math.max(look.width - 14, 0), height: 36, opacity: (1 - narrowness(look.width)) * look.shown });
    const mark = markOf(look);
    set(disc, mark);
    set(group, mark);
    for (const { y, pitch, icon, lit } of places) {
      const lift = liftOf(look, y, pitch);
      icon.style.transform = lift ? `translateX(${lift}px)` : "";
      lit.setAttribute("transform", `translate(${ICON_AT - ICON / 2 + lift} ${y - ICON / 2})`);
    }
    // At rest without names there is room for the ring around the disc of what the keyboard is on.
    const shows = look.width === NARROW ? NARROW + BUMP : look.width - 1;
    inside.current.style.clipPath = look.width >= WIDE ? "" : `inset(-4px ${WIDE - shows}px -4px -4px)`;
    if (stage.current) stage.current.style.transform = now.frame && Math.abs(look.width - (now.rail ? NARROW : WIDE)) > 0.1 ? `translateX(${look.width - (now.rail ? NARROW : WIDE)}px)` : "";
  }, [inside, stage]);

  /** Where everything is. The page's own place may be scrolled out of sight, and then it has no mark. */
  const measure = useCallback(() => {
    const now = state.current;
    if (!now || !aside.current || !over.current) return;
    const box = aside.current.getBoundingClientRect();
    now.height = box.height;
    for (const svg of [under.current, over.current]) {
      svg?.setAttribute("width", String(WIDE + BUMP));
      svg?.setAttribute("height", String(box.height));
    }
    now.target = undefined;
    now.places = [...aside.current.querySelectorAll<HTMLElement>("[data-page]")].flatMap((button) => {
      const at = button.getBoundingClientRect();
      const y = at.top - box.top + at.height / 2;
      const room = button.parentElement!.getBoundingClientRect();
      if (button.dataset.page === page && at.top + at.height / 2 > room.top && at.top + at.height / 2 < room.bottom) now.target = y;
      const lit = over.current!.querySelector<SVGGElement>(`[data-lit="${button.dataset.page}"]`);
      const icon = button.querySelector<HTMLElement>(".nav-icon");
      return lit && icon ? [{ y, pitch: at.height + 1, icon, lit }] : [];
    });
  }, [aside, page]);

  /** Everything is where it belongs, at once. */
  const rest = useCallback(() => {
    const now = state.current;
    if (!now) return;
    cancelAnimationFrame(now.frame);
    now.frame = 0;
    now.width.rest(now.rail ? NARROW : WIDE);
    now.shown.rest(now.target === undefined ? 0 : 1);
    if (now.target !== undefined) for (const end of [now.upper, now.lower]) end.rest(now.target);
    if (stage.current) stage.current.style.willChange = "";
    draw();
  }, [draw, stage]);

  useLayoutEffect(() => {
    const first = !state.current;
    const now = (state.current ??= { width: new Weight(rail ? NARROW : WIDE), upper: new Weight(0), lower: new Weight(0), shown: new Weight(0, 0.005), height: 0, down: true, rail, frame: 0, seen: 0, places: [] });
    now.rail = rail;
    measure();
    if (first || calm.matches) return rest();
    // One that was not there comes up where it belongs.
    if (now.target !== undefined && now.shown.at < 0.01) for (const end of [now.upper, now.lower]) end.rest(now.target);
    if (now.target !== undefined) now.down = now.target >= (now.upper.at + now.lower.at) / 2;
    const step = (time: number) => {
      const seconds = (time - now.seen) / 1000;
      now.seen = time;
      const there = [now.width.pull(EDGE, now.rail ? NARROW : WIDE, seconds), now.shown.pull(EDGE, now.target === undefined ? 0 : 1, seconds)];
      if (now.target !== undefined) there.push(now.upper.pull(now.down ? REAR : FRONT, now.target, seconds), now.lower.pull(now.down ? FRONT : REAR, now.target, seconds));
      if (there.every(Boolean)) return rest();
      draw();
      now.frame = requestAnimationFrame(step);
    };
    if (!now.frame) {
      now.seen = performance.now();
      now.frame = requestAnimationFrame(step);
      if (stage.current && Math.abs(now.width.at - (rail ? NARROW : WIDE)) > 1) stage.current.style.willChange = "transform";
    }
    draw();
  }, [rail, page, measure, rest, draw, stage]);

  // The window's size, larger text, or a list of pages that scrolls move everything at once.
  useLayoutEffect(() => {
    const again = () => {
      measure();
      if (state.current?.frame) draw();
      else rest();
    };
    const sizes = new ResizeObserver(again);
    sizes.observe(aside.current!);
    const scrolls = aside.current!;
    scrolls.addEventListener("scroll", again, true);
    return () => {
      sizes.disconnect();
      scrolls.removeEventListener("scroll", again, true);
    };
  }, [aside, measure, rest, draw]);
  useLayoutEffect(() => () => cancelAnimationFrame(state.current?.frame ?? 0), []);

  return {
    under: (
      <svg ref={under} className="sidebar-under" aria-hidden="true">
        <path />
        <rect rx={6} />
      </svg>
    ),
    /** Lies over the buttons: where the disc covers an icon, the icon has the disc's colour. */
    over: (
      <svg ref={over} className="sidebar-over" aria-hidden="true">
        <clipPath id={clip}>
          <rect />
        </clipPath>
        <g clipPath={`url(#${clip})`}>
          <rect />
          {icons.map(({ id, icon: Icon }) => (
            <g key={id} data-lit={id}>
              <Icon size={ICON} />
            </g>
          ))}
        </g>
      </svg>
    ),
  };
}
