/** The shape of the sidebar and how it moves, as in the phone's app (`ui/Bar.kt` and `ui/Travel.kt` there). */

/** How hard something is pulled to where it belongs, and how much holds it back, for a mass of 1. */
interface Pull {
  stiffness: number;
  damping: number;
}

/** The end of the mark in front goes ahead and the other comes after, which is what stretches it. */
export const FRONT: Pull = { stiffness: 520, damping: 36 };
export const REAR: Pull = { stiffness: 210, damping: 26 };
/** The sidebar's own edge, and the bump that comes and goes. */
export const EDGE: Pull = { stiffness: 540, damping: 46 };

/** Short enough for the springs to be true whatever the screen's rate, in seconds. */
const STEP = 0.002;
/** The longest a frame counts for: after a hitch the motion goes on from where it was seen last. */
const FRAME = 0.032;

/** Something on a spring: where it is, and how fast it goes, which it keeps whatever pulls it next. */
export class Weight {
  at: number;
  private speed = 0;
  /** Too little to see. */
  private readonly still: number;

  constructor(at: number, still = 0.05) {
    this.at = at;
    this.still = still;
  }

  /** Goes on for so many seconds. Says whether it is there. */
  pull({ stiffness, damping }: Pull, to: number, seconds: number): boolean {
    for (let left = Math.min(seconds, FRAME); left > 0; left -= STEP) {
      const step = Math.min(left, STEP);
      this.speed += (stiffness * (to - this.at) - damping * this.speed) * step;
      this.at += this.speed * step;
    }
    if (Math.abs(this.at - to) > this.still || Math.abs(this.speed) > this.still * 20) return false;
    this.rest(to);
    return true;
  }

  rest(to: number) {
    this.at = to;
    this.speed = 0;
  }
}

/** The sidebar with names, and with icons only. The icons stand in the same place in both. */
export const WIDE = 224;
export const NARROW = 51;
/** How far an icon's middle is from the left. */
export const ICON_AT = 25.5;
/** How far the bump stands out over the edge at rest, and how far each of its feet is from its middle. */
export const BUMP = 13;
const FOOT = 33;
const SHOULDER = 14;
const ROUND = 12;
/** The disc in the bump, and how deep its middle lies in it. */
const DISC = 36;
const DEEP = 9;
/** The mark beside a name, which the disc comes out of. */
const BAR = { wide: 3, long: 16, at: 8.5 };

const mix = (from: number, to: number, part: number) => from + (to - from) * part;

export interface Look {
  /** Where the sidebar's edge is, and how high it is. */
  width: number;
  height: number;
  /** The upper and the lower end of the mark, as the middles of the pages they come from. */
  from: number;
  to: number;
  /** From 0 to 1, how much there is of it: none on a page the sidebar does not list. */
  shown: number;
}

/** How much of the way to icons only the sidebar is. */
export const narrowness = (width: number) => Math.min(Math.max((WIDE - width) / (WIDE - NARROW), 0), 1);

/** The bump for where its ends are: the longer it is, the lower. */
function bumpOf({ width, from, to, shown }: Look) {
  const part = Math.max(0.5, (2 * FOOT) / (to - from + 2 * FOOT));
  return { part, height: BUMP * part * shown * narrowness(width), top: from - FOOT, bottom: to + FOOT };
}

/** The sidebar's outline, half a pixel in so that its line is sharp. */
export function outline(look: Look): string {
  const { height: out, top, bottom } = bumpOf(look);
  const [left, up, right, down] = [0.5, 0.5, look.width - 0.5, look.height - 0.5];
  const corner = (x: number, y: number) => `A${ROUND} ${ROUND} 0 0 1 ${x} ${y}`;
  const bump =
    out < 0.05
      ? ""
      : `V${top}C${right} ${top + SHOULDER} ${right + out} ${top + SHOULDER} ${right + out} ${top + FOOT}V${bottom - FOOT}C${right + out} ${bottom - SHOULDER} ${right} ${bottom - SHOULDER} ${right} ${bottom}`;
  return `M${left + ROUND} ${up}H${right - ROUND}${corner(right, up + ROUND)}${bump}V${down - ROUND}${corner(right - ROUND, down)}H${left + ROUND}${corner(left, down - ROUND)}V${up + ROUND}${corner(left + ROUND, up)}Z`;
}

/** The accent's mark: a short bar beside a name, the disc in the bump without them, and anything between. */
export function markOf(look: Look) {
  const { part } = bumpOf(look);
  const narrow = narrowness(look.width);
  const stretch = (look.to - look.from) * 0.42;
  const sunk = BUMP * (1 - part) * 0.55;
  const width = mix(BAR.wide, DISC * (0.62 + 0.38 * part), narrow) * look.shown;
  const height = mix(BAR.long, DISC, narrow) * look.shown + stretch * look.shown;
  const x = mix(BAR.at, NARROW - DEEP - sunk, narrow);
  const y = (look.from + look.to) / 2;
  return { x: x - width / 2, y: y - height / 2, width, height, rx: Math.min(width, height) / 2 };
}

/** How far to the right an icon at `y` stands, as the bump lifts it out of the row. */
export function liftOf(look: Look, y: number, reach: number): number {
  const near = Math.max(0, 1 - Math.abs((look.from + look.to) / 2 - y) / reach);
  const { part } = bumpOf(look);
  const far = NARROW - DEEP - BUMP * (1 - part) * 0.55 - ICON_AT;
  return near * near * (3 - 2 * near) * far * narrowness(look.width) * look.shown;
}
