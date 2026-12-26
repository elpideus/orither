import { ChartBar, Check, CheckCheck, CircleAlert, Clock3, Contact, FileText, Image, MapPin, Mic, Music, Sticker, Video, type LucideIcon } from "lucide-react";

import type { Media, Tick } from "../client";

export const KINDS: Record<Media["kind"], LucideIcon> = {
  image: Image,
  video: Video,
  gif: Video,
  voice: Mic,
  audio: Music,
  document: FileText,
  sticker: Sticker,
  location: MapPin,
  contact: Contact,
  poll: ChartBar,
};

const TICKS: Record<Tick, [LucideIcon, string]> = {
  sending: [Clock3, "Being sent"],
  failed: [CircleAlert, "Not sent"],
  sent: [Check, "Sent"],
  delivered: [CheckCheck, "Delivered"],
  read: [CheckCheck, "Read"],
  played: [CheckCheck, "Played"],
};

/** How far one of the person's own messages got. */
export function Ticks({ state }: { state: Tick | null }) {
  if (!state) return null;
  const [Icon, label] = TICKS[state];
  return <Icon className="wa-ticks" data-state={state} size={state === "sending" ? 12 : 15} aria-label={label} />;
}
