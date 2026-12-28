import { AppWindow, Copy, KeyRound, ListX, TriangleAlert, X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useMemo, useState, type Ref } from "react";

import { isTurnedOff } from "../../core/access";
import { announce } from "../../core/island";
import { call, focusedId, media, select, useNotice, usePeers } from "../../core/link";
import { listed, spring } from "../../core/motion";
import { store, useStore } from "../../core/store";
import { OffNotice, useOff } from "../../ui/Access";
import { Button, CopyButton, IconButton, when } from "../../ui/kit";
import { menuOf } from "../../ui/Menu";
import { PhonePicture } from "../../ui/PhonePicture";
import { Bone, RowBones, Skeleton } from "../../ui/Skeleton";
import { findCode } from "../messages/code";
import "./notifications.css";

/** A notification as the phone describes it. */
interface Shown {
  key: string;
  app: string;
  label: string;
  title: string;
  text: string;
  time: number;
  picture: boolean;
  conversation: string | null;
}

export interface Kept extends Shown {
  peer: string;
}

/** Kept while the window lives, so that Home shows them at once, and an away phone's stay readable. */
const kept = store<Kept[]>([]);
const change = (next: (all: Kept[]) => Kept[]) => kept.set(next(kept.get()));

/** The phones that have said what they have, or that they cannot. */
const heard = store<string[]>([]);

export interface Notifications {
  all: Kept[];
  /** Nothing is known of them yet. */
  loading: boolean;
}

/** Every phone's notifications, kept current as they come and go. For Home alone, which is there once. */
export function useNotifications(): Notifications {
  const peers = usePeers() ?? [];
  const online = peers.filter((peer) => peer.online).map((peer) => peer.id);
  const linked = peers.map(({ id }) => id).join(",");
  const key = online.join(",");

  useEffect(() => change((all) => all.filter((entry) => linked.includes(entry.peer))), [linked]);
  useEffect(() => {
    for (const peer of online) {
      call<Shown[]>("notifications", "list", {}, peer)
        .then((list) => change((all) => [...all.filter((entry) => entry.peer !== peer), ...(list ?? []).map((shown) => ({ ...shown, peer }))]), () => {})
        .then(() => heard.set([...new Set([...heard.get(), peer])]));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);

  useNotice<Shown>(
    "notifications",
    "posted",
    (shown, peer) => peer && change((all) => [{ ...shown, peer }, ...all.filter((entry) => !(entry.key === shown.key && entry.peer === peer))]),
    { everyPhone: true },
  );
  useNotice<{ key: string }>("notifications", "removed", ({ key: gone }, peer) => change((all) => all.filter((entry) => !(entry.key === gone && entry.peer === peer))), { everyPhone: true });

  const all = useStore(kept);
  const known = useStore(heard);
  return { all, loading: all.length === 0 && online.some((peer) => !known.includes(peer)) };
}

/** One app's notifications on one phone, newest first. */
interface Bundle {
  id: string;
  entries: Kept[];
}

function bundled(all: Kept[]): Bundle[] {
  const groups = Map.groupBy([...all].sort((a, b) => b.time - a.time), ({ peer, app }) => `${peer}/${app}`);
  return [...groups].map(([id, entries]) => ({ id, entries }));
}

/** How many places there are while they load. */
const EXPECTED = 4;

/** How long a reason one did not open stays on screen. */
const PROBLEM_LASTS = 12_000;

const dismiss = (entries: Kept[]) => entries.forEach(({ key, peer }) => void call("notifications", "dismiss", { key }, peer).catch(() => {}));

function open(entry: Kept) {
  if (entry.peer !== focusedId()) void select(entry.peer);
  void call("notifications", "open", { key: entry.key, app: entry.app, label: entry.label, title: entry.title, conversation: entry.conversation }, entry.peer).catch((error: unknown) =>
    announce({ id: "note-open", icon: TriangleAlert, title: `${entry.label} did not open`, detail: String(error), tone: "problem", lasts: PROBLEM_LASTS }),
  );
}

function Row({ entry, at = 0, from, rest = [], onMore, ref }: { entry: Kept; /** Where it is in the list. */ at?: number; from?: string; rest?: Kept[]; onMore?: () => void; ref?: Ref<HTMLLIElement> }) {
  const phone = (usePeers() ?? []).find(({ id }) => id === entry.peer);
  const picture = entry.picture ? media.url("notifications", "picture", { key: entry.key }, entry.peer) : media.url("apps", "icon", { package: entry.app }, entry.peer);
  const code = findCode(entry.text);
  const text = [entry.title, entry.text].filter(Boolean).join("\n");
  const copy = (words: string) => () => void call("clipboard", "copy", { text: words });
  const entries = () => [
    { icon: AppWindow, label: `Open in ${entry.label}`, disabled: !phone?.online, run: () => open(entry) },
    "line" as const,
    code !== null && { icon: KeyRound, label: `Copy the code ${code}`, run: copy(code) },
    text !== "" && { icon: Copy, label: "Copy text", run: copy(text) },
    "line" as const,
    { icon: X, label: "Dismiss", disabled: !phone?.online, run: () => dismiss([entry]) },
    rest.length > 0 && { icon: ListX, label: `Dismiss all from ${entry.label}`, disabled: !phone?.online, run: () => dismiss([entry, ...rest]) },
  ];
  const facts = [entry.title ? entry.label : null, from].filter(Boolean).join(" · ");
  return (
    <motion.li ref={ref} {...listed(at)} className="note" data-away={!phone?.online} {...menuOf(entry.label, entries)}>
      <button type="button" className="row" onClick={() => open(entry)} disabled={!phone?.online}>
        <PhonePicture key={picture} className="note-picture" src={picture} peer={entry.peer} person={entry.picture} />
        <strong dir="auto">{entry.title || entry.label}</strong>
        <time>{when(entry.time)}</time>
        <p>
          {facts}
          {facts && entry.text && " · "}
          <span dir="auto" className="note-text">{entry.text}</span>
        </p>
      </button>
      <span className="note-tools">
        {code && (
          <CopyButton text={code} label={`Copy ${code}`}>
            <span className="note-copy">Copy</span>
            {code}
          </CopyButton>
        )}
        {phone?.online && <IconButton icon={X} label={rest.length ? `Dismiss all from ${entry.label}` : "Dismiss"} size={15} onClick={() => dismiss([entry, ...rest])} />}
      </span>
      {onMore && (
        <Button kind="quiet" className="note-more" onClick={onMore}>
          <span>
            {rest.length} more from {entry.label}
          </span>
        </Button>
      )}
    </motion.li>
  );
}

/** The phones' notifications on Home, one row for each app; a click opens each where it leads. */
export function NotificationList({ notes: { all, loading } }: { notes: Notifications }) {
  const bundles = useMemo(() => bundled(all), [all]);
  const [opened, setOpened] = useState<string[]>([]);
  const phones = usePeers() ?? [];
  const off = useOff("notifications");
  const there = all.filter(({ peer }) => phones.some(({ id, online }) => id === peer && online));

  // The phone's name is said only where it is not the one the window shows.
  const nameOf = (peer: string) => (peer === focusedId() ? undefined : phones.find(({ id }) => id === peer)?.device.name);

  return (
    <section className="home-list" aria-labelledby="home-notes">
      <div className="note-head">
        <h2 id="home-notes">Notifications</h2>
        {there.length > 1 && (
          <Button kind="quiet" onClick={() => dismiss(there)}>
            Clear all
          </Button>
        )}
      </div>
      {off && !isTurnedOff(off) && <OffNotice access={off} />}
      {bundles.length === 0 &&
        (!off || isTurnedOff(off)) &&
        (loading && !off ? (
          <Skeleton className="home-rows" on="group">
            <RowBones count={EXPECTED} picture={<Bone className="note-picture" />} />
          </Skeleton>
        ) : (
          <p className="home-none">{off ? "Turned off on the phone." : "Nothing new."}</p>
        ))}
      <motion.ul layout transition={spring.glide} className="home-rows">
        <AnimatePresence initial={false} mode="popLayout">
          {bundles.flatMap(({ id, entries: [first, ...rest] }, at) => {
            const spread = opened.includes(id);
            const from = nameOf(first.peer);
            const more = rest.length > 0 && !spread ? () => setOpened([...opened, id]) : undefined;
            return [
              <Row key={`${first.peer}/${first.key}`} entry={first} at={at} from={from} rest={spread ? [] : rest} onMore={more} />,
              ...(spread ? rest.map((entry, below) => <Row key={`${entry.peer}/${entry.key}`} entry={entry} at={below} from={from} />) : []),
            ];
          })}
        </AnimatePresence>
      </motion.ul>
    </section>
  );
}
