import { useEffect, useMemo, useRef, useState, type RefObject } from "react";

import { Search } from "../../../ui/kit";
import { Popover, type Point } from "../../../ui/Menu";
import { emojiGroups, recentEmoji, usedEmoji, type Group } from "./emoji";

const FOUND = 120;

interface Picking {
  one?: boolean;
  onPick: (emoji: string) => void;
  onClose: () => void;
}

/** Every emoji, by group or by name. It stays open after a pick, unless one is all that is wanted. */
export function EmojiPicker({ open, anchor, ...picking }: Picking & { open: boolean; anchor: RefObject<HTMLElement | null> | Point }) {
  return (
    <Popover open={open} anchor={anchor} onClose={picking.onClose} className="wa-emoji">
      <Emoji {...picking} />
    </Popover>
  );
}

function Emoji({ one, onPick, onClose }: Picking) {
  const box = useRef<HTMLDivElement>(null);
  // Once the panel has noted where the focus was, to give it back there.
  useEffect(() => box.current?.querySelector("input")?.focus({ preventScroll: true }), []);
  const [groups, setGroups] = useState<Group[]>();
  const [search, setSearch] = useState("");
  const [recent] = useState(recentEmoji);
  useEffect(() => void emojiGroups().then(setGroups), []);
  const words = search.trim().toLowerCase();
  const shown = useMemo<Group[]>(() => {
    if (!groups) return [];
    if (words) return [{ title: "", emoji: groups.flatMap(({ emoji }) => emoji).filter((one) => one.words.includes(words)).slice(0, FOUND) }];
    const used = recent.map((emoji) => ({ emoji, name: emoji, words: "" }));
    return [...(used.length ? [{ title: "Recent", emoji: used }] : []), ...groups];
  }, [groups, words, recent]);
  const pick = (emoji: string) => {
    usedEmoji(emoji);
    onPick(emoji);
    if (one) onClose();
  };
  return (
    <div ref={box} className="wa-emoji-in" role="dialog" aria-label="Emoji">
      <Search value={search} onChange={setSearch} placeholder="Search emoji" />
      <div className="wa-emoji-all">
        {shown.map(({ title, emoji }) => (
          <section key={title}>
            {title && <h3>{title}</h3>}
            <div>
              {emoji.map(({ emoji, name }) => (
                <button key={emoji} title={name} aria-label={name} onClick={() => pick(emoji)}>
                  {emoji}
                </button>
              ))}
            </div>
          </section>
        ))}
        {words && shown[0]?.emoji.length === 0 && <p className="dim">No emoji by that name</p>}
      </div>
    </div>
  );
}
