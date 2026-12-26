import { ArrowRight, CircleX, Copy, X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useState } from "react";

import { dismiss, useActivities, type Activity } from "../core/island";
import { call } from "../core/link";
import { spring, timing } from "../core/motion";
import { Button, IconButton } from "./kit";
import { menuOf } from "./Menu";

function Toast({ activity }: { activity: Activity }) {
  const { icon: Icon, title, detail, progress, action, cancel, tone } = activity;
  const [ending, setEnding] = useState(false);
  const act = () => {
    action?.run();
    dismiss(activity.id);
  };
  const end = () => {
    setEnding(true);
    cancel?.();
  };
  const entries = () => [
    action && { icon: ArrowRight, label: action.label, run: act },
    { icon: Copy, label: "Copy text", run: () => void call("clipboard", "copy", { text: [title, detail].filter(Boolean).join("\n") }) },
    "line" as const,
    cancel ? { icon: CircleX, label: "Cancel", disabled: ending, run: end } : { icon: X, label: "Dismiss", run: () => dismiss(activity.id) },
  ];
  return (
    <motion.li
      className="toast"
      {...menuOf(title, entries)}
      data-tone={tone}
      layout="position"
      initial={{ opacity: 0, y: 16, scale: 0.97 }}
      animate={{ opacity: 1, y: 0, scale: 1, transition: timing.pop }}
      exit={{ opacity: 0, y: 8, transition: timing.popOut }}
      transition={spring.glide}
    >
      <Icon size={17} />
      <div className="toast-words">
        <strong>{title}</strong>
        {detail && <p>{detail}</p>}
        {progress !== undefined && <progress value={progress} max={1} aria-label={title} />}
      </div>
      {action && <Button onClick={act}>{action.label}</Button>}
      {cancel ? (
        <Button disabled={ending} onClick={end}>
          Cancel
        </Button>
      ) : (
        <IconButton icon={X} label="Dismiss" size={15} onClick={() => dismiss(activity.id)} />
      )}
    </motion.li>
  );
}

/** What just happened, at the bottom of the window: the last three things. */
export function Toasts() {
  const shown = useActivities().slice(-3);
  return (
    <ol className="toasts" aria-live="polite">
      <AnimatePresence initial={false}>
        {shown.map((activity) => (
          <Toast key={activity.id} activity={activity} />
        ))}
      </AnimatePresence>
    </ol>
  );
}
