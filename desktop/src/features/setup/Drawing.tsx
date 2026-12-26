import { Search } from "lucide-react";
import { motion, useReducedMotion } from "motion/react";

import { spring } from "../../core/motion";
import type { Step } from "./cable";

/** Where stock Android's questions show in the middle of the screen. Other makers put them at the bottom. */
const MIDDLE = ["google", "motorola"];

/** How wide the words of the rows are that no step is about, which are only hinted at. */
const OTHERS = [62, 44, 70, 52, 58, 40, 66, 50];

const Other = ({ width }: { width: number }) => (
  <li className="drawn-other">
    <i style={{ width: `${width}%` }} />
  </li>
);

/** The phone's screen at one step, drawn from the phone's own words, with the thing to tap standing out. `search`: what found it. `cut`: only its upper part. */
export function PhoneDrawing({ screen, brand, search = null, cut = false }: { screen: Step["screen"]; brand: string; search?: string | null; cut?: boolean }) {
  const { title, rows, press, as, times, tick } = screen;
  if (as === "button") {
    return (
      <div className="drawn-phone" data-asks={MIDDLE.includes(brand) ? "middle" : "bottom"} data-cut={cut} aria-hidden="true">
        <ul>
          {OTHERS.map((width) => (
            <Other key={width} width={width} />
          ))}
        </ul>
        <div className="drawn-dialog">
          <strong>{title}</strong>
          {tick && <p className="drawn-tick">{tick}</p>}
          <p className="drawn-button">{press}</p>
        </div>
      </div>
    );
  }
  return (
    <div className="drawn-phone" data-cut={cut} aria-hidden="true">
      {search ? (
        <p className="drawn-search">
          <Search size="1.2em" />
          {search}
        </p>
      ) : (
        <strong>{title}</strong>
      )}
      <ul>
        {!search && <Other width={OTHERS[0]} />}
        {rows.map((row) => (
          <li key={row} data-press={row === press}>
            <span>{row}</span>
            {row === press && times && <b className="num">{times}×</b>}
            {row === press && as === "switch" && <i />}
          </li>
        ))}
        {OTHERS.slice(rows.length).map((width) => (
          <Other key={width} width={width} />
        ))}
      </ul>
    </div>
  );
}

const APP = 24;
const grid = (columns: number, rows: number, left: number, top: number, step: number) =>
  Array.from({ length: columns * rows }, (_, index) => ({ x: left + (index % columns) * step, y: top + Math.floor(index / columns) * step }));
const ON_PHONE = [...grid(3, 3, 60, 60, 34), ...grid(3, 1, 60, 204, 34)];
const ON_COMPUTER = grid(4, 2, 357, 64, 50);

/** The phone's apps on the computer, and what else shows there, in the order it comes. */
const ARRIVES = [...ON_COMPUTER.map((at) => ({ ...at, width: APP, height: APP })), { x: 354, y: 162, width: 86, height: 59 }, { x: 451, y: 162, width: 86, height: 59 }];

/** `now` goes in while it is looked at, `gone` is pulled out for good. */
export type Plug = "out" | "in" | "now" | "gone";

/** How far the plug is below the phone while it is out. */
const OUT = 24;
const wire = (out: number) => `M106 ${278 + out}V306A20 20 0 0 0 126 326H198A20 20 0 0 0 218 306V263A20 20 0 0 1 238 243`;
const AT = {
  out: { plug: { y: OUT, opacity: 1 }, wire: { d: wire(OUT), opacity: 1 } },
  in: { plug: { y: 0, opacity: 1 }, wire: { d: wire(0), opacity: 1 } },
  gone: { plug: { y: OUT, opacity: 0 }, wire: { d: wire(OUT), opacity: 0 } },
};

/** The phone, the cable and Orither on the computer, which fills with what the phone has as far as `filled` says. */
export function CableDrawing({ plug, filled = 0 }: { plug: Plug; filled?: number }) {
  const still = useReducedMotion();
  const to = AT[plug === "now" ? "in" : plug];
  const from = plug === "now" && !still ? AT.out : undefined;
  const transition = still ? { duration: 0 } : spring.settle;
  const here = Math.round(filled * ARRIVES.length);
  return (
    <svg className="drawn-cable" viewBox="0 0 600 340" data-over={plug === "gone"} aria-hidden="true">
      <rect className="drawn-device" x="44" y="20" width="124" height="236" rx="22" />
      <path className="drawn-device" d="M96 40h20" />
      {ON_PHONE.map(({ x, y }) => (
        <rect key={`${x},${y}`} className="drawn-app" x={x} y={y} width={APP} height={APP} rx="6" />
      ))}
      <rect className="drawn-device" x="262" y="40" width="290" height="196" rx="14" />
      <path className="drawn-device" d="M238 236h338l-9 14H247z" />
      <rect className="drawn-pane" x="277" y="55" width="62" height="166" rx="8" />
      <path className="drawn-names" d="M289 73h30M289 93h38M289 107h32M289 121h36M289 135h28" />
      {ARRIVES.map((box, index) => (
        <motion.rect
          key={`${box.x},${box.y}`}
          className="drawn-arrived"
          {...box}
          rx="6"
          initial={false}
          animate={index < here ? { opacity: 1, scale: 1 } : { opacity: 0, scale: 0.6 }}
          transition={transition}
        />
      ))}
      <motion.path className="drawn-wire" initial={from?.wire ?? false} animate={to.wire} transition={transition} />
      <motion.rect className="drawn-plug" x="97" y="256" width="18" height="22" rx="4" initial={from?.plug ?? false} animate={to.plug} transition={transition} />
    </svg>
  );
}
