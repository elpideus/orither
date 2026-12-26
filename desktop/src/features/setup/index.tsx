import { useEffect } from "react";
import { MonitorSmartphone, MousePointerClick, TriangleAlert, Usb } from "lucide-react";

import { useAccess } from "../../core/access";
import type { Feature } from "../../core/feature";
import { announce, dismiss } from "../../core/island";
import { useNotice, usePeers, usePhone } from "../../core/link";
import { viewScreen } from "../apps/screen";
import { launch, type App } from "../apps/shared";
import { SETUP } from "./cable";

const WARNING_LASTS = 8_000;

const asked = (session: string) => `screen-${session}`;
const clicks = (phone: string) => `touch-${phone}`;

/** Says what a phone waits for before its screen shows here, why its window is gone, and what to do when it refuses this computer's clicks. */
function Ambient() {
  const phones = usePeers() ?? [];
  const nameOf = (peer: string | null) => phones.find(({ id }) => id === peer)?.device.name ?? "your phone";
  useNotice<{ session: string }>("screen", "asking", ({ session }, peer) => announce({ id: asked(session), icon: MonitorSmartphone, title: `Answer on ${nameOf(peer)}`, detail: "It asks before it shows its screen here." }), { everyPhone: true });
  useNotice<{ session: string }>("screen", "allowed", ({ session }) => dismiss(asked(session)), { everyPhone: true });
  useNotice<{ session: string }>(
    "screen",
    "refused",
    ({ session }, peer) => {
      dismiss(asked(session));
      announce({ id: `refused-${peer}`, icon: MonitorSmartphone, title: `${nameOf(peer)} did not show its screen`, detail: "The question on the phone was turned down.", lasts: WARNING_LASTS });
    },
    { everyPhone: true },
  );
  useNotice<{ id: string; title: string; detail: string; problem: boolean; again?: { app: App | null } | null; phone?: string }>("screen", "gone", ({ id, title, detail, problem, again, phone }) =>
    announce({
      id: `gone-${id}`,
      icon: problem ? TriangleAlert : MonitorSmartphone,
      title,
      detail,
      action: again ? { label: "Open here", run: () => void (again.app ? launch(again.app, true, phone) : viewScreen(phone)) } : undefined,
      lasts: WARNING_LASTS,
      tone: problem ? "problem" : undefined,
    }),
  );
  // Nobody waits for the answer any more: the window was closed, or the phone went.
  useNotice<{ session: string }>("screen", "closed", ({ session }) => dismiss(asked(session)), { everyPhone: true });
  useNotice<{ phone: string }>("screen", "touch", ({ phone }) =>
    announce({
      id: clicks(phone),
      icon: MousePointerClick,
      title: `Clicks don't reach ${phone}`,
      detail: "Its page in Settings has what to turn on. Setting it up with a cable again does it too.",
      tone: "problem",
    }),
  );
  const phone = usePhone()?.device.name;
  const touch = useAccess().data?.items.find(({ id }) => id === "touch")?.state;
  // What the message asks for is done.
  useEffect(() => {
    if (phone && touch === "ready") dismiss(clicks(phone));
  }, [phone, touch]);
  return null;
}

export const setupFeature: Feature = { id: SETUP, title: "Set up", icon: Usb, Ambient };
