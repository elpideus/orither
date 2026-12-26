/** A CSS time in milliseconds. The built app's style sheets say `.22s` where `motion.css` says `220ms`. */
export function milliseconds(time: string): number {
  const said = time.trim();
  return parseFloat(said) * (said.endsWith("ms") ? 1 : 1000) || 0;
}

const token = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();

/** How long something of `motion.css` lasts, such as `--move`, in milliseconds, for what a script animates. */
export const lasts = (name: string) => milliseconds(token(name));

/** A curve of `motion.css`, such as `--ease-out`. */
export const curve = (name: string) => token(name) || "ease-out";
