import { type CSSProperties, type ReactNode, useLayoutEffect, useRef } from "react";

/** Each of so many. */
export const times = (count: number, draw: (at: number) => ReactNode) => Array.from({ length: count }, (_, at) => draw(at));

/** A width in percent for the words of row `at`: no two rows that follow each other have the same, and it is the same every time. */
export const uneven = (at: number, from = 38, to = 74) => from + (((at * 37 + 11) % 60) / 60) * (to - from);

/** How many things of `height` fill the window from top to bottom. */
export const filling = (height: number) => Math.ceil(window.innerHeight / height);

/** One that goes as another comes is followed by that one: the photos of an album, once the albums are there. */
const FOLLOWS = 100;
/** How many there are, since when the last one that went had been there, and when the light set out for all of them. */
const all = { count: 0, went: -Infinity, since: 0, light: 0 };

interface Props {
  /** Those of what comes, so that it lies as that does. */
  className?: string;
  /** What it lies on, where that is not the window itself. */
  on?: "surface" | "group" | "raised";
  /** The way in which there may be more of it: it fades out there. */
  open?: "down" | "up";
  style?: CSSProperties;
  /** Within a line of words. */
  inline?: boolean;
  children?: ReactNode;
}

/**
 * The place of what is still on its way, in the shape of what comes: the same elements with the same
 * classes, and `Bone` and `Words` where its pictures and words will be. So nothing moves when it is there.
 * It is there from the start and shows after 300 ms (`awaited` in `motion.css`), or at once in the place of one
 * that showed. One light passes over all there is of them, and one word tells of it to who cannot see it.
 */
export function Skeleton({ className = "", on, open, style, inline, children }: Props) {
  const Element = inline ? "span" : "div";
  const element = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const now = performance.now();
    const since = now - all.went < FOLLOWS ? all.since : now;
    if (all.count === 0 && since === now) all.light = now;
    all.count += 1;
    element.current!.style.setProperty("--since", `${since - now}ms`);
    element.current!.style.setProperty("--light", `${all.light - now}ms`);
    return () => {
      all.count -= 1;
      [all.went, all.since] = [performance.now(), since];
    };
  }, []);
  return (
    <Element ref={element} className={`${className} skeleton`} data-on={on} data-open={open} style={style} role="status" aria-label="Loading">
      {children}
    </Element>
  );
}

/** Where a picture, an icon or a button will be. */
export const Bone = ({ round, width, height = width, className = "", style }: { round?: boolean; width?: number | string; height?: number | string; className?: string; style?: CSSProperties }) => (
  <span className={`${className} bone`} data-round={round} style={{ width, height, ...style }} />
);

/** Where words will be: as high as the lines they stand in, and so wide, in percent or as CSS says it. */
export const Words = ({ wide = "100%", lines = 1 }: { wide?: number | string; lines?: number }) =>
  times(lines, (at) => <span key={at} className="bone-words" style={{ width: at > 0 && at === lines - 1 ? "62%" : typeof wide === "number" ? `${wide}%` : wide }} />);

/** Rows of people, chats or apps: a picture, a name with a time, and a line under it. As many as fill the window, if it is not said. */
export const RowBones = ({ count = filling(52), picture, className = "row", time = true }: { count?: number; picture: ReactNode; className?: string; time?: boolean }) =>
  times(count, (at) => (
    <div key={at} className={className}>
      {picture}
      <strong>
        <Words wide={uneven(at)} />
      </strong>
      {time && (
        <time>
          <Words wide="2.25rem" />
        </time>
      )}
      <p>
        <Words wide={uneven(at + 5, 52, 94)} />
      </p>
    </div>
  ));

/** Where the line about a setting will be, once it is known what to say of it. */
export const LineBone = ({ wide = "16rem" }: { wide?: string }) => (
  <Skeleton on="group" inline>
    <Words wide={wide} />
  </Skeleton>
);

const Switch = () => <Bone width={36} height={20} style={{ borderRadius: 10 }} />;

/** Where a setting's switch will be, once it is known how it is set. */
export const SwitchBone = () => (
  <Skeleton on="group">
    <Switch />
  </Skeleton>
);

const CONTROLS = { switch: <Switch />, button: <Bone width="5.5rem" height="var(--control)" style={{ borderRadius: "var(--r-control)" }} />, choice: <Bone round width={18} />, places: <Bone width="9.75rem" height="var(--control)" style={{ borderRadius: "var(--r-control)" }} />, none: null };

/** Settings before it is known what there is to set: how many lines are about each, and what sets it. */
export const OptionBones = ({ of }: { of: [lines: number, by: keyof typeof CONTROLS][] }) => (
  <Skeleton className="settings-options" on="group">
    {of.map(([lines, by], at) => (
      <div key={at} className="option">
        <strong>
          <Words wide={`${uneven(at, 9, 15)}rem`} />
        </strong>
        {lines > 0 && (
          <p>
            <Words wide={uneven(at + 5, 62, 88)} lines={lines} />
          </p>
        )}
        {CONTROLS[by] && <div className="settings-state">{CONTROLS[by]}</div>}
      </div>
    ))}
  </Skeleton>
);

/** What was said, by whom: how wide each bubble is, in how many lines. The last ones are at the bottom. */
const SAID: [mine: boolean, wide: string, lines: number][] = [
  [false, "15rem", 1],
  [false, "22rem", 2],
  [true, "11rem", 1],
  [false, "18rem", 1],
  [true, "20rem", 2],
  [true, "8rem", 1],
  [false, "13rem", 1],
  [false, "24rem", 3],
  [true, "16rem", 1],
  [false, "9rem", 1],
];

/** A conversation, from its end up. */
export const BubbleBones = ({ row = "bubble-row", bubble = "bubble" }: { row?: string; bubble?: string }) =>
  times(filling(40), (at) => {
    const [mine, wide, lines] = SAID[at % SAID.length];
    return (
      <div key={at} className={row} data-mine={mine} data-first={mine !== SAID.at((at % SAID.length) - 1)![0]}>
        <div className={bubble} data-mine={mine} style={{ width: wide }}>
          <Words lines={lines} />
        </div>
      </div>
    );
  });
