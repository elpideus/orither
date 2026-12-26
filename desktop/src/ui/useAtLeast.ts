import { useSyncExternalStore } from "react";

const asked = new Map<number, MediaQueryList>();

function query(width: number) {
  let found = asked.get(width);
  if (!found) asked.set(width, (found = matchMedia(`(width >= ${width}px)`)));
  return found;
}

/** Whether the window is at least so wide, for a page that shows more beside each other on a large screen. */
export function useAtLeast(width: number): boolean {
  return useSyncExternalStore(
    (changed) => {
      const media = query(width);
      media.addEventListener("change", changed);
      return () => media.removeEventListener("change", changed);
    },
    () => query(width).matches,
  );
}
