import { useRef } from "react";
import { RotateCcw, Smartphone, TriangleAlert } from "lucide-react";

import type { Feature } from "../../core/feature";
import { announce, dismiss } from "../../core/island";
import { call, useNotice } from "../../core/link";

const ID = "helper";
const SETTLED_LASTS = 8_000;
/** Long enough to read why it stopped, and what to do. */
const EXPLAINED_LASTS = 15_000;

/**
 * Tells what happens while the computer starts Orither's helper on the phone without a cable, and
 * why it had stopped: the helper dies with the phone's USB debugging, as when another computer
 * switches it to Wi-Fi, and until it runs again texts, copying from the phone, opening apps and
 * calls from the computer wait.
 */
function Ambient() {
  // Why the helper stopped, while the computer starts it again.
  const stopped = useRef<string | null>(null);
  useNotice<{ why: string }>(ID, "lost", ({ why }) => {
    stopped.current = why;
    announce({
      id: ID,
      icon: TriangleAlert,
      title: "Orither stopped on your phone",
      detail: `${why} Texts, copying from the phone, opening apps and calls from here wait until it runs again.`,
      tone: "problem",
    });
  });
  useNotice(ID, "waking", () =>
    announce({
      id: ID,
      icon: RotateCcw,
      title: stopped.current ? "Starting Orither on your phone again" : "Starting Orither on your phone",
      detail: stopped.current ?? "Over Wi-Fi, no cable needed",
    }),
  );
  useNotice(ID, "rehearsing", () =>
    announce({ id: ID, icon: RotateCcw, title: "Setting up restarts", detail: "So your phone needs no cable after one" }),
  );
  const askAgain = { label: "Ask again", run: () => void call(ID, "rehearse").catch(() => {}) };
  useNotice(ID, "asking", () =>
    announce({
      id: ID,
      icon: Smartphone,
      title: "Check your phone",
      detail: "Tap Allow, with Always allow on this network ticked. Nothing there? Tap Orither's notification on the phone.",
      action: askAgain,
    }),
  );
  useNotice<{ error: string }>(ID, "unrehearsed", ({ error }) =>
    announce({
      id: ID,
      icon: Smartphone,
      title: "Restarts are not covered yet",
      detail: `${error} Orither works on your phone now; this is only for after it restarts.`,
      action: askAgain,
      lasts: EXPLAINED_LASTS,
    }),
  );
  useNotice(ID, "woke", () => dismiss(ID));
  useNotice<{ why: string }>(ID, "back", ({ why }) => {
    stopped.current = null;
    announce({ id: ID, icon: RotateCcw, title: "Orither runs on your phone again", detail: why, lasts: EXPLAINED_LASTS });
  });
  useNotice(ID, "rehearsed", () =>
    announce({
      id: ID,
      icon: RotateCcw,
      title: "Restarts are covered",
      detail: "Your phone starts Orither again by itself",
      lasts: SETTLED_LASTS,
    }),
  );
  useNotice<{ error: string }>(ID, "failed", ({ error }) =>
    announce({
      id: ID,
      icon: TriangleAlert,
      title: "Orither could not start on your phone",
      detail: error,
      lasts: stopped.current ? undefined : EXPLAINED_LASTS,
      tone: "problem",
    }),
  );
  return null;
}

export const helper: Feature = { id: ID, title: "Helper", icon: RotateCcw, Ambient };
