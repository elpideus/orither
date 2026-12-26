import { ArrowDownUp, CircleStop, Download, TriangleAlert } from "lucide-react";

import type { Feature } from "../../core/feature";
import { announce, dismiss } from "../../core/island";
import { call, useNotice } from "../../core/link";
import { bytes } from "../../ui/kit";

/** How far the file is that moves now, of the files that go together. */
interface Progress {
  id: number;
  name: string;
  index: number;
  count: number;
  done: number;
  total: number | null;
}

/** Nothing more of them is on its way. */
interface Ended {
  id: number;
  /** Where the person cancelled the rest. */
  cancelled: "here" | "there" | null;
  name: string;
  arrived: number;
  count: number;
}

const WARNING_LASTS = 8_000;
const CANCELLED_LASTS = 5_000;
const SAVED_LASTS = 6_000;

/** Puts what is moving between the devices, and what went wrong, on the island. */
function Ambient() {
  useNotice<Progress>("transfer", "progress", ({ id, name, index, count, done, total }) =>
    announce({
      id: `transfer-${id}`,
      icon: ArrowDownUp,
      title: name,
      detail: count > 1 ? `${index + 1} of ${count} · ${bytes(done)}` : bytes(done),
      progress: total ? done / total : undefined,
      cancel: () => void call("transfer", "cancel", { id }),
    }),
  );
  useNotice<Ended>("transfer", "ended", ({ id, cancelled, name, arrived, count }) => {
    if (!cancelled) return dismiss(`transfer-${id}`);
    const before = arrived > 0 ? `${arrived} of ${count} files arrived before that.` : `${count} files`;
    announce({ id: `transfer-${id}`, icon: CircleStop, title: cancelled === "here" ? "Cancelled" : "Cancelled on the phone", detail: count > 1 ? before : name, lasts: CANCELLED_LASTS });
  });
  useNotice<{ id: number; name: string; count: number; folder: string }>("transfer", "saved", ({ id, name, count, folder }) =>
    announce({
      id: `saved-${id}`,
      icon: Download,
      title: count > 1 ? `${count} files` : name,
      detail: `Saved in ${folder}`,
      lasts: SAVED_LASTS,
      action: { label: "Show", run: () => void call("transfer", "show", { id }) },
    }),
  );
  const warn = ({ error }: { error: string }) =>
    announce({ id: "problem", icon: TriangleAlert, title: "That didn't work", detail: error, lasts: WARNING_LASTS, tone: "problem" });
  useNotice("transfer", "failed", warn);
  useNotice("screen", "failed", warn);
  // Stopped on the phone, by somebody or by another app there, is not a failure.
  useNotice<{ id: string; error: string; stopped?: boolean }>("hardware", "failed", ({ id, error, stopped }) =>
    stopped ? announce({ id: `stopped-${id}`, icon: CircleStop, title: `${id[0].toUpperCase()}${id.slice(1)} stopped`, detail: error, lasts: WARNING_LASTS }) : warn({ error }),
  );
  useNotice("whatsapp", "failed", warn);
  return null;
}

export const transfers: Feature = { id: "transfers", title: "Transfers", icon: ArrowDownUp, Ambient };
