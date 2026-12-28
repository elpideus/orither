import { Check } from "lucide-react";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { call } from "../../../core/link";
import { Button, Dialog, Search } from "../../../ui/kit";
import { Bone, filling, RowBones, Skeleton } from "../../../ui/Skeleton";
import { dialled } from "../../calls/number";
import { useNativeChats } from "../client";
import { readable } from "../readable";
import { Face } from "./Face";
import { plain } from "./mentions";

/** Who a message can go to: a chat, or someone in the address book. */
interface Someone {
  id: string;
  title: string;
  number: string | null;
  group: boolean;
}

/** WhatsApp forwards a message to this many at once. */
const MOST = 5;

type Known = Omit<Someone, "group">;

function useEveryone(): { everyone: Someone[]; loading: boolean } {
  const chats = useNativeChats();
  const [people, setPeople] = useState<Known[]>();
  useEffect(() => void call<{ people: Known[] }>("whatsapp", "people").then(({ people }) => setPeople(readable(people)), () => setPeople([])), []);
  const everyone = useMemo(() => {
    const written = (chats ?? []).map(({ id, title, number, kind }) => ({ id, title, number, group: kind === "group" }));
    const known = new Set((chats ?? []).flatMap(({ ids }) => ids));
    return [...written, ...(people ?? []).filter(({ id }) => !known.has(id)).map((person) => ({ ...person, group: false }))];
  }, [chats, people]);
  return { everyone, loading: !chats || !people };
}

interface Picking {
  /** Several may be picked, and are sent to at once. */
  several?: boolean;
  onPick: (ids: string[]) => void;
}

/** Picks who to write to, or, with `several`, who a message is forwarded to. */
export function Picker({ open, title, onClose, ...picking }: Picking & { open: boolean; title: string; onClose: () => void }) {
  return (
    <Dialog open={open} title={title} onClose={onClose}>
      <Choosing {...picking} />
    </Dialog>
  );
}

function Choosing({ several, onPick }: Picking) {
  const { everyone, loading } = useEveryone();
  const [search, setSearch] = useState("");
  const [picked, setPicked] = useState<string[]>([]);
  const words = plain(search.trim());
  const digits = words.replace(/[\s()+-]/g, "");
  const shown = everyone.filter(({ title, number }) => plain(title).includes(words) || (digits.length > 2 && dialled(number ?? "").includes(digits)));
  const box = useRef<HTMLDivElement>(null);
  // The dialog gives the search the focus once it has noted where the focus was.
  useLayoutEffect(() => box.current?.querySelector("input")?.setAttribute("data-autofocus", ""), []);
  const pick = (id: string) => {
    if (!several) return onPick([id]);
    setPicked((picked) => (picked.includes(id) ? picked.filter((one) => one !== id) : [...picked, id].slice(0, MOST)));
  };
  return (
    <div className="wa-picker" ref={box}>
      <Search value={search} onChange={setSearch} placeholder="Search by name or number" />
      <div className="wa-picker-list">
        {shown.map(({ id, title, number, group }) => (
          <button key={id} className="row" data-selected={picked.includes(id)} aria-pressed={several ? picked.includes(id) : undefined} onClick={() => pick(id)}>
            <Face id={id} name={title} group={group} size={36} />
            <strong dir="auto">{title}</strong>
            {picked.includes(id) && <Check size={17} />}
            <p className="num">{group ? "Group" : number}</p>
          </button>
        ))}
        {shown.length === 0 &&
          (loading ? (
            <Skeleton on="raised" open="down">
              <RowBones count={filling(104)} picture={<Bone round width={36} />} time={false} />
            </Skeleton>
          ) : (
            <p className="dim">Nobody by that name</p>
          ))}
      </div>
      {several && (
        <footer>
          <span className="dim">{picked.length === MOST ? `${MOST} at most` : ""}</span>
          <Button kind="primary" disabled={picked.length === 0} onClick={() => onPick(picked)}>
            {picked.length > 1 ? `Send to ${picked.length}` : "Send"}
          </Button>
        </footer>
      )}
    </div>
  );
}
