/**
 * The ref of a bar at the foot of a page, for writing or in its place. What pops up stays above it,
 * however tall it grows: --foot is its height.
 */
export function foot(bar: HTMLElement | null) {
  if (!bar) return;
  const { style } = document.documentElement;
  const watch = new ResizeObserver(() => style.setProperty("--foot", `${bar.offsetHeight}px`));
  watch.observe(bar);
  return () => {
    watch.disconnect();
    style.removeProperty("--foot");
  };
}
