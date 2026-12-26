import { type RefObject, useCallback, useLayoutEffect, useMemo, useRef, useState } from "react";

import { peerName } from "../core/link";
import type { Nav } from "../core/nav";
import { pageOf, start, step, visit, type Place, type Trail } from "../core/trail";
import { features } from "../features";
import { categories } from "../features/settings/registry";

const exists = (page: string) => page === "home" || page === "link" || features.some(({ id, Page }) => id === page && Page);

/** What a place is called: its page, or the page inside it. */
function titleOf(path: string): string {
  const [page, inside, one] = path.split("/");
  if (page === "home") return "Home";
  if (page === "link") return "Link a phone";
  if (page === "files" && inside) return path.slice(path.lastIndexOf("/") + 1);
  if (page === "settings" && inside) return (inside === "phones" && one && peerName(one)) || categories.find(({ id }) => id === inside)?.title || "Settings";
  return features.find(({ id }) => id === page)?.title ?? page;
}

/** What scrolls on a page. Going back finds it where it was. */
const SCROLLERS = ".page-body, .settings-main, .split-list, .collection";

/** How long a page has to fill, in ms, before it is left at its top. */
const FILLS = 1_500;

/** The places the person goes through, so that Back, Alt+Left and the mouse's back button lead over them as in a browser. */
export function useTrail(stage: RefObject<HTMLElement | null>): Nav & Pick<Trail, "way" | "within"> {
  const [trail, setTrail] = useState(() => start("home"));
  const place = trail.places[trail.at];
  const scrolled = useRef(new WeakMap<Place, number[]>());
  const scrollers = useCallback(() => [...(stage.current?.querySelectorAll(SCROLLERS) ?? [])], [stage]);
  const now = useRef(place);
  now.current = place;

  const move = useCallback(
    (next: (trail: Trail) => Trail) => {
      scrolled.current.set(now.current, scrollers().map(({ scrollTop }) => scrollTop));
      setTrail(next);
    },
    [scrollers],
  );
  const go = useCallback((path: string, instead?: boolean) => move((trail) => visit(trail, exists(pageOf(path)) ? path : "home", instead)), [move]);
  const back = useCallback((steps = 1) => move((trail) => step(trail, -steps)), [move]);

  useLayoutEffect(() => {
    const were = scrolled.current.get(place);
    if (!were?.some(Boolean)) return;
    const until = performance.now() + FILLS;
    let frame = 0;
    const put = () => {
      const now = scrollers();
      const there = were.every((top, index) => {
        if (now[index]) now[index].scrollTop = top;
        return top === 0 || (now[index] && now[index].scrollTop > top - 2);
      });
      if (!there && performance.now() < until) frame = requestAnimationFrame(put);
    };
    put();
    // Whoever scrolls on their own is not pulled back.
    const stop = () => cancelAnimationFrame(frame);
    const events = ["wheel", "pointerdown", "keydown"] as const;
    for (const event of events) window.addEventListener(event, stop);
    return () => {
      stop();
      for (const event of events) window.removeEventListener(event, stop);
    };
  }, [place, scrollers]);

  const page = pageOf(place.path);
  return useMemo(
    () => ({
      page,
      rest: place.path.slice(page.length + 1),
      go,
      back,
      before: trail.places.slice(0, trail.at).map(({ path }) => titleOf(path)).reverse(),
      forward: trail.at < trail.places.length - 1,
      way: trail.way,
      within: trail.within,
    }),
    [page, place, go, back, trail],
  );
}
