import { X } from "lucide-react";
import { AnimatePresence } from "motion/react";
import { type ReactNode, useRef } from "react";

import { bytes, IconButton } from "../../ui/kit";
import { useLeaving } from "../../ui/useLeaving";

interface Props {
  count: number;
  /** All of them together, if every one says it. */
  size?: number;
  onClear: () => void;
  /** What can be done with them. */
  children: ReactNode;
}

function Bar({ count, size, onClear, children }: Props) {
  const bar = useRef<HTMLDivElement>(null);
  return (
    <div ref={bar} className="selection-bar" role="toolbar" aria-label="Selection" data-leaving={useLeaving(bar)}>
      <IconButton icon={X} label="Select nothing (Esc)" onClick={onClear} />
      <span className="selection-count num" role="status">
        {count} selected{size ? <span className="dim"> · {bytes(size)}</span> : null}
      </span>
      {children}
    </div>
  );
}

/** Lies over the foot of a list as long as something in it is selected. */
export const SelectionBar = (props: Props) => <AnimatePresence>{props.count > 0 && <Bar key="bar" {...props} />}</AnimatePresence>;
