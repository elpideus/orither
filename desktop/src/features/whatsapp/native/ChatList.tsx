import { Archive, ArrowLeft, Ban, BellOff, ChevronDown, Pin, SquarePen } from "lucide-react";
import { memo, useMemo, useState, type ReactNode, type Ref } from "react";

import { Back } from "../../../ui/Back";
import { Empty, IconButton, Search, when } from "../../../ui/kit";
import { Bone, filling, RowBones, Skeleton } from "../../../ui/Skeleton";
import { Unread } from "../../../ui/Unread";
import { useRows } from "../../../ui/useRows";
import { dialled } from "../../calls/number";
import type { Last, NativeChat } from "../client";
import { formatted } from "../format";
import { said } from "../words";
import { Face } from "./Face";
import { useFound, type Found } from "./found";
import { useTyping } from "./live";
import { KINDS, Ticks } from "./marks";
import { plain } from "./mentions";
import type { Menued } from "./useChatMenu";

function Words({ group, last }: { group: boolean; last: Last }) {
  if (last.deleted) {
    return (
      <>
        <Ban size={14} />
        <em>{said(last)}</em>
      </>
    );
  }
  const Icon = last.kind ? KINDS[last.kind] : undefined;
  const words = formatted(said(last));
  return (
    <>
      {last.mine && <Ticks state={last.state} />}
      {group && !last.mine && <span className="wa-preview-from">{last.from}: </span>}
      {Icon && <Icon size={14} />}
      <span dir="auto" className="wa-cut">{words}</span>
    </>
  );
}

function Preview({ chat, open }: { chat: NativeChat; open: boolean }) {
  const typing = useTyping(chat.id);
  let inside: ReactNode = null;
  if (typing) {
    const who = chat.kind === "group" ? `${typing.from}: ` : "";
    inside = <span className="wa-cut wa-live">{who + (typing.state === "recording" ? "recording a voice message…" : "typing…")}</span>;
  } else if (chat.draft && !open) {
    inside = (
      <>
        <span className="wa-draft">Draft:</span>
        <span dir="auto" className="wa-cut">{chat.draft}</span>
      </>
    );
  } else if (chat.last) inside = <Words group={chat.kind === "group"} last={chat.last} />;
  return <span className="wa-preview-text">{inside}</span>;
}

const ChatRow = memo(function ChatRow({ chat, open, tabIndex, onOpen, onMenu }: { chat: NativeChat; open: boolean; tabIndex: number; onOpen: (id: string) => void; onMenu: Menued }) {
  const waiting = chat.unread > 0 || chat.marked;
  return (
    <div className="wa-chat" data-unread={waiting} onContextMenu={(event) => onMenu(chat, event)}>
      <button className="row wa-chat-row" data-row={chat.id} tabIndex={tabIndex} data-selected={open} aria-current={open || undefined} onClick={() => onOpen(chat.id)}>
        <Face id={chat.id} name={chat.title} group={chat.kind === "group"} size={44} />
        <strong dir="auto">{chat.title}</strong>
        {chat.at > 0 && <time>{when(chat.at)}</time>}
        <p className="wa-preview">
          <Preview chat={chat} open={open} />
          <span className="wa-marks">
            {chat.muted && <BellOff size={14} aria-label="Muted" />}
            {chat.pinned && <Pin size={14} aria-label="Pinned" />}
            <Unread count={chat.unread} marked={chat.marked} muted={chat.muted} />
          </span>
        </p>
      </button>
      <button className="wa-chat-more" tabIndex={-1} aria-label={`More for ${chat.title}`} onClick={({ currentTarget }) => onMenu(chat, currentTarget)}>
        <ChevronDown size={16} />
      </button>
    </div>
  );
});

function FoundRow({ found, onOpen, ...row }: { found: Found; onOpen: () => void; tabIndex: number }) {
  const Icon = found.kind ? KINDS[found.kind] : undefined;
  return (
    <button className="row wa-found-row" {...row} onClick={onOpen}>
      <strong dir="auto">{found.title}</strong>
      <time>{when(found.at)}</time>
      <p>
        {Icon && <Icon size={13} />}
        {found.mine ? "You: " : found.from !== found.title ? `${found.from}: ` : ""}
        <bdi>{found.text}</bdi>
      </p>
    </button>
  );
}

const chatBones = () => <RowBones className="row wa-chat-row" count={filling(62)} picture={<Bone round width={44} />} />;

/** The whole column, before it is known whose WhatsApp the page is. */
export const ChatListBones = () => (
  <Skeleton className="pane wa-list" on="surface" open="down">
    <div className="pane-head messages-search">
      <Bone round width={16} style={{ margin: "0 8px 0 0" }} />
      <Bone width="auto" height="var(--control)" style={{ flex: 1, borderRadius: "var(--r-control)" }} />
      <Bone round width={16} style={{ margin: "0 8px" }} />
    </div>
    <div className="split-list wa-chats">{chatBones()}</div>
  </Skeleton>
);

/** The row that leads to the archived chats, or back from them. */
const ARCHIVED = "archived";
const foundId = ({ chat, id }: Found) => `${chat}/${id}`;

/** The chats, with what finds one: its name, or words in any of its messages. */
export function ChatList({ ref, chats, open, onOpen, onMenu, onNew }: { ref: Ref<HTMLElement>; chats: NativeChat[] | undefined; open: string | null; onOpen: (chat: string, message?: string) => void; onMenu: Menued; onNew: () => void }) {
  const [archive, setArchive] = useState(false);
  const [search, setSearch] = useState("");
  const found = useFound(search);

  const words = plain(search.trim());
  const digits = words.replace(/[\s()+-]/g, "");
  const shown = useMemo(
    () => chats?.filter(({ title, number, archived }) => (words ? plain(title).includes(words) || (digits.length > 2 && dialled(number ?? "").includes(digits)) : archived === archive)),
    [chats, archive, words, digits],
  );
  const archived = chats?.filter(({ archived }) => archived) ?? [];
  const waiting = archived.filter(({ unread, marked }) => unread > 0 || marked).length;

  const folder = !words && (archive || archived.length > 0);
  const { list, row } = useRows([...(folder ? [ARCHIVED] : []), ...(shown ?? []).map(({ id }) => id), ...(found ?? []).map(foundId)], open);

  return (
    <>
      <div
        className="pane-head messages-search"
        onKeyDown={(event) => {
          if (event.key !== "Escape" || !search) return;
          event.preventDefault();
          setSearch("");
        }}
      >
        <Back />
        <Search value={search} onChange={setSearch} placeholder="Search WhatsApp" />
        <IconButton icon={SquarePen} label="Write to someone" onClick={onNew} />
      </div>
      {chats ? (
        <nav ref={ref} className="split-list wa-chats" aria-label="Chats" {...list}>
          {folder &&
            (archive ? (
              <button className="row wa-folder" {...row(ARCHIVED)} onClick={() => setArchive(false)}>
                <ArrowLeft size={18} />
                <strong>Archived</strong>
              </button>
            ) : (
              <button className="row wa-folder" {...row(ARCHIVED)} onClick={() => setArchive(true)}>
                <Archive size={18} />
                <strong>Archived</strong>
                {waiting > 0 && <span className="meta num">{waiting}</span>}
              </button>
            ))}
          {shown?.map((chat) => (
            <ChatRow key={chat.id} chat={chat} open={chat.id === open} tabIndex={row(chat.id).tabIndex} onOpen={onOpen} onMenu={onMenu} />
          ))}
          {words && found && found.length > 0 && (
            <>
              <h3 className="wa-list-title">Messages</h3>
              {found.map((one) => (
                <FoundRow key={foundId(one)} {...row(foundId(one))} found={one} onOpen={() => onOpen(one.chat, one.id)} />
              ))}
            </>
          )}
          {shown?.length === 0 && !(words && found?.length) && (
            <Empty title={words ? "Nothing found" : archive ? "Nothing archived" : "No chats yet"}>{!words && !archive && <p>Your chats come from your phone in a minute or two, the first time.</p>}</Empty>
          )}
        </nav>
      ) : (
        <Skeleton className="split-list wa-chats" on="surface" open="down">
          {chatBones()}
        </Skeleton>
      )}
    </>
  );
}
