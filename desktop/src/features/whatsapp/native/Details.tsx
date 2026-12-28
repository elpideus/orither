import { Archive, BellOff, Copy, MessageCircle, Pin, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { call } from "../../../core/link";
import { IconButton, Toggle } from "../../../ui/kit";
import { menuOf, onEscape } from "../../../ui/Menu";
import { Bone, RowBones, Skeleton, Words } from "../../../ui/Skeleton";
import { useLeaving } from "../../../ui/useLeaving";
import { dialled } from "../../calls/number";
import type { NativeChat } from "../client";
import { formatted } from "../format";
import { readable } from "../readable";
import { attempt } from "./act";
import { Face } from "./Face";
import type { Person } from "./mentions";
import { staying } from "./time";

export interface About extends NativeChat {
  people: Person[];
  about: string;
  /** Seconds its messages stay; 0 for good. */
  disappears: number;
  /** Only its admins write in it, and the person is none. */
  quiet: boolean;
}

/** A chat's details as this computer has them, and again whenever `again` changes. */
export function useAbout(chat: string, again: unknown): [About | undefined, (about: string) => void] {
  const [about, setAbout] = useState<About>();
  useEffect(() => void call<About>("whatsapp", "about", { chat }).then((about) => setAbout(readable(about)), () => {}), [chat, again]);
  return [about, (words) => setAbout((about) => about && { ...about, about: words })];
}

/** Who a chat is with: their words about themselves, or a group's description and people. */
export function Details({ chat, about, onAbout, onPerson, onClose }: { chat: NativeChat; about: About | undefined; onAbout: (about: string) => void; onPerson: (id: string) => void; onClose: () => void }) {
  const [asking, setAsking] = useState(true);
  const box = useRef<HTMLElement>(null);
  const leaving = useLeaving(box);
  useEffect(() => {
    // As it is now, from WhatsApp; without a connection, what is kept stays.
    call<{ about: string | null }>("whatsapp", "info", { chat: chat.id })
      .then(({ about }) => about && onAbout(about), () => {})
      .finally(() => setAsking(false));
  }, [chat.id]);
  const group = chat.kind === "group";
  const people = about?.people ?? [];
  const set = (how: object) => void attempt("Not changed", "set_chat", { chat: chat.id, ...how });
  return (
    <aside ref={box} className="wa-details" data-leaving={leaving} aria-label={`About ${chat.title}`} onKeyDown={onEscape(onClose)}>
      <header>
        <h2>{group ? "Group" : "Contact"}</h2>
        <IconButton icon={X} label="Close" onClick={onClose} autoFocus />
      </header>
      <div className="wa-details-who">
        <Face id={chat.id} name={chat.title} group={group} size={96} />
        <h3 dir="auto" className="selectable">{chat.title}</h3>
        {chat.number && <p className="selectable num">{chat.number}</p>}
        {group && people.length > 0 && <p>{people.length === 1 ? "1 member" : `${people.length} members`}</p>}
      </div>
      {about?.about ? (
        <p className="wa-details-about selectable">{formatted(about.about, { links: true })}</p>
      ) : (
        asking && (
          <Skeleton className="wa-details-about" on="surface">
            <Words lines={2} />
          </Skeleton>
        )
      )}
      {about !== undefined && about.disappears > 0 && <p className="wa-details-about dim">New messages disappear after {staying(about.disappears)}.</p>}
      <div className="settings-options">
        {(
          [
            [BellOff, "Mute", "No notifications from it", chat.muted, (on) => set({ muted_until: on ? -1 : 0 })],
            [Pin, "Pin", "Keep it at the top", chat.pinned, (on) => set({ pinned: on })],
            [Archive, "Archive", "Out of the way, in Archived", chat.archived, (on) => set({ archived: on })],
          ] as [typeof Pin, string, string, boolean, (on: boolean) => void][]
        ).map(([Icon, label, words, on, change]) => (
          <div key={label} className="option">
            <Icon size={18} />
            <strong>{label}</strong>
            <p>{words}</p>
            <Toggle on={on} label={label} onChange={change} />
          </div>
        ))}
      </div>
      {group && !about && (
        <Skeleton className="wa-members" on="surface">
          <h3>
            <Words wide="4.5rem" />
          </h3>
          <RowBones count={6} picture={<Bone round width={36} />} time={false} />
        </Skeleton>
      )}
      {group && people.length > 0 && (
        <section className="wa-members" aria-label="Members">
          <h3>Members</h3>
          {people.map(({ id, name, number, admin, me }) => (
            <button
              key={id}
              className="row"
              disabled={me}
              onClick={() => onPerson(id)}
              {...menuOf(name, () => [
                { icon: MessageCircle, label: "Message", run: () => onPerson(id) },
                !!number && { icon: Copy, label: "Copy number", run: () => void call("clipboard", "copy", { text: dialled(number) }) },
              ])}
            >
              <Face id={id} name={name} size={36} />
              <strong dir="auto">{name}</strong>
              {admin && <span className="meta">Admin</span>}
              {number && number !== name && <p className="num">{number}</p>}
            </button>
          ))}
        </section>
      )}
    </aside>
  );
}
