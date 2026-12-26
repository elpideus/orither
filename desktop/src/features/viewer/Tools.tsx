import { RotateCw, ZoomIn, ZoomOut } from "lucide-react";
import type { RefObject } from "react";
import { createPortal } from "react-dom";

import { IconButton } from "../../ui/kit";

/** What every way of showing something gets from the viewer. */
export interface Stage {
  /** The phone it is on, and whether that is connected. */
  peer: string | undefined;
  online: boolean;
  /** The room there is for it. */
  room: { width: number; height: number };
  /** Whether it is the one that is looked at, and not one that waits beside it. */
  active: boolean;
  /** Where its own buttons go in the bar. */
  tools: Element | null;
  /** What it does with a key, and whether it took it. */
  keys: RefObject<((event: KeyboardEvent) => boolean) | null>;
  /** Two fingers sideways on a trackpad lead to the one beside it. */
  swipe: (event: WheelEvent) => void;
}

/** Closer, farther, and how close it is now, which is also the way back to all of it. */
export function Zoom({ tools, percent, whole, onBy, onWhole, onTurn }: { tools: Element | null; percent: number; whole: boolean; onBy: (factor: number) => void; onWhole: () => void; onTurn?: () => void }) {
  if (!tools) return null;
  return createPortal(
    <>
      <IconButton icon={ZoomOut} label="Zoom out (-)" disabled={whole} onClick={() => onBy(1 / STEP)} />
      <button type="button" className="viewer-percent num" title={whole ? "Show its actual size (1)" : "Show all of it (0)"} aria-label={`${percent} percent. ${whole ? "Show its actual size" : "Show all of it"}`} onClick={onWhole}>
        {percent}%
      </button>
      <IconButton icon={ZoomIn} label="Zoom in (+)" onClick={() => onBy(STEP)} />
      {onTurn && <IconButton icon={RotateCw} label="Turn (R)" onClick={onTurn} />}
    </>,
    tools,
  );
}

/** How much closer one press takes one. */
export const STEP = 1.4;
