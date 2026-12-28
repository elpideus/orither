// How the phone buzzes, as a function of time alone: the page asks at every frame, and the film at each of its own.

export type Kind = "message" | "code" | "call";

interface Buzz { /** Start and length of each buzz in a round, in seconds. The lengths are those of the recordings. */ beats: [number, number][]; round: number; light: { r: number; g: number; b: number } }

export const BUZZES: Record<Kind, Buzz> = {
  message: { beats: [[0, 0.24], [0.38, 0.34]], round: 4.6, light: { r: 1, g: 0.34, b: 0.2 } },
  code: { beats: [[0, 0.54]], round: 3.9, light: { r: 0.2, g: 0.48, b: 1 } },
  call: { beats: [[0, 1.14], [1.6, 1.14]], round: 4.1, light: { r: 1, g: 0.55, b: 0.12 } },
};

const smooth = (from: number, to: number, x: number) => {
  const t = Math.min(1, Math.max(0, (x - from) / (to - from)));
  return t * t * (3 - 2 * t);
};

/** How hard it buzzes, and how much light gets out, `since` seconds after the first beat. */
export function buzzAt(kind: Kind, since: number): { shake: number; light: number } {
  if (since < 0) return { shake: 0, light: 0 };
  const { beats, round } = BUZZES[kind];
  const at = since % round;
  let shake = 0;
  for (const [start, long] of beats) shake = Math.max(shake, smooth(start, start + 0.03, at) * (1 - smooth(start + long - 0.05, start + long + 0.04, at)));
  // The screen comes on with the first beat and stays on for a while, as a phone's does.
  const [last, long] = beats[beats.length - 1];
  const light = smooth(0, 0.12, at) * (1 - smooth(last + long + 1, last + long + 2.1, at));
  return { shake, light };
}

/** The beats that started after `from` and up to `to`: each sends a ring over the desk, and a sound. */
export function beatsBetween(kind: Kind, from: number, to: number): { at: number; long: number }[] {
  const { beats, round } = BUZZES[kind];
  const found: { at: number; long: number }[] = [];
  for (let n = Math.max(0, Math.floor(from / round)); n * round <= to; n++)
    for (const [start, long] of beats) {
      const at = n * round + start;
      if (at > from && at <= to) found.push({ at, long });
    }
  return found;
}
