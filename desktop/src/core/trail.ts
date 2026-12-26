/** One place the person was: a page, and what it showed, as "settings/phones/<id>". */
export interface Place {
  path: string;
}

/** The places gone through, and which of them is shown. */
export interface Trail {
  places: Place[];
  at: number;
  /** How the last step went, for the way the page comes in: into the page before, out of it, or elsewhere. */
  way: "in" | "out" | "to";
  /** Whether it stayed on the same page, and only what that shows is another. */
  within: boolean;
}

const KEPT = 40;

export const start = (path: string): Trail => ({ places: [{ path }], at: 0, way: "to", within: false });

export const pageOf = (path: string) => path.split("/", 1)[0];

const inside = (inner: string, outer: string) => inner.startsWith(`${outer}/`);

const wayFrom = (now: string, then: string): Pick<Trail, "way" | "within"> => ({ way: inside(then, now) ? "in" : inside(now, then) ? "out" : "to", within: pageOf(now) === pageOf(then) });

/** Goes to a place. `instead` takes the one that is left out of the trail, for another choice on the same page. */
export function visit(trail: Trail, path: string, instead = false): Trail {
  const now = trail.places[trail.at].path;
  if (now === path) return trail;
  const before = trail.places.slice(0, trail.at + (instead ? 0 : 1));
  // Where this leads back to the place before, the two are one.
  const places = (before.at(-1)?.path === path ? before : [...before, { path }]).slice(-KEPT);
  return { places, at: places.length - 1, ...wayFrom(now, path) };
}

/** Goes back or forward, as far as there is somewhere to go. */
export function step(trail: Trail, by: number): Trail {
  const at = Math.min(Math.max(trail.at + by, 0), trail.places.length - 1);
  if (at === trail.at) return trail;
  const [now, then] = [trail.places[trail.at].path, trail.places[at].path];
  return { ...trail, at, ...wayFrom(now, then) };
}
