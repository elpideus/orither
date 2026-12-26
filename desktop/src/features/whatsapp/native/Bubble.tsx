import { Ban, ChevronDown, Clock3, Forward, RotateCw, SmilePlus } from "lucide-react";
import { memo, useEffect, useMemo, useRef, useState, type ReactNode } from "react";

import { call } from "../../../core/link";
import { Popover, under, type Point } from "../../../ui/Menu";
import type { Message, Quote } from "../client";
import { formatted, onlyEmoji } from "../format";
import { carried } from "../words";
import { Carried, Elsewhere, LinkCard } from "./Carried";
import { KINDS, Ticks } from "./marks";
import { Album } from "./Picture";
import { useTalk } from "./talk";
import { time } from "./time";

const COLOURS = 8;

/** One of a few colours, always the same for the same person. */
const colourOf = (id: string) => [...id].reduce((sum, letter) => (sum * 31 + letter.charCodeAt(0)) >>> 0, 7) % COLOURS;

export function QuoteWords({ quote }: { quote: Pick<Quote, "from" | "text" | "kind" | "thumb"> }) {
  const Icon = quote.kind ? KINDS[quote.kind] : undefined;
  return (
    <>
      <span className="wa-quote-words">
        <strong dir="auto">{quote.from}</strong>
        <span>
          {Icon && <Icon size={13} />}
          {quote.text ? <bdi>{formatted(quote.text)}</bdi> : carried(quote.kind)}
        </span>
      </span>
      {quote.thumb && <img src={`data:image/jpeg;base64,${quote.thumb}`} alt="" />}
    </>
  );
}

/** Who reacted, with the focus, so that the keyboard is in it. */
function Who({ children }: { children: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => (box.current?.querySelector("button") ?? box.current)?.focus({ preventScroll: true }), []);
  return (
    <div ref={box} className="wa-who" role="dialog" aria-label="Reactions" tabIndex={-1}>
      {children}
    </div>
  );
}

function Reactions({ messages }: { messages: Message[] }) {
  const { chat } = useTalk();
  const [who, setWho] = useState<{ at: Point; open: boolean }>();
  const close = () => setWho((who) => who && { ...who, open: false });
  const reactions = messages.flatMap(({ id, reactions }) => reactions.map((reaction) => ({ ...reaction, id })));
  if (reactions.length === 0) return null;
  const emoji = [...new Set(reactions.map(({ emoji }) => emoji))];
  return (
    <>
      <button className="wa-reactions" aria-label={`${reactions.length} reactions. Show who`} onClick={({ currentTarget }) => setWho({ at: under(currentTarget), open: true })}>
        {emoji.slice(0, 4).join("")}
        {reactions.length > 1 && <small className="num">{reactions.length}</small>}
      </button>
      {who && (
        <Popover open={who.open} anchor={who.at} onClose={close}>
          <Who>
            {reactions.map(({ id, emoji, from, mine }, index) =>
              mine ? (
                <button
                  key={index}
                  onClick={() => {
                    close();
                    void call("whatsapp", "react", { chat, id, emoji: "" }).catch(() => {});
                  }}
                >
                  <span>{emoji}</span>
                  You
                  <small>Press to take it back</small>
                </button>
              ) : (
                <p key={index}>
                  <span>{emoji}</span>
                  {from}
                </p>
              ),
            )}
          </Who>
        </Popover>
      )}
    </>
  );
}

function Meta({ message }: { message: Message }) {
  return (
    <span className="wa-meta num" data-edited={message.edited}>
      {message.edited && "Edited "}
      {time(message.at)}
      {message.mine && <Ticks state={message.state} />}
    </span>
  );
}

const PICTURES = new Set(["image", "video", "gif"]);

function Body({ message }: { message: Message }) {
  const large = !message.media && !message.quote && onlyEmoji(message.text);
  return (
    <>
      {message.media && <Carried key={String(message.media.better)} message={message} media={message.media} />}
      {message.elsewhere && <Elsewhere what={message.elsewhere} />}
      {message.link && <LinkCard link={message.link} />}
      {message.waiting && (
        <em className="wa-quiet">
          <Clock3 size={14} />
          Waiting for this message. It may take a moment.
        </em>
      )}
      {message.text && (
        <span className="wa-text" data-large={large}>
          <bdi>{formatted(message.text, { mentions: message.mentions, links: true })}</bdi>
        </span>
      )}
    </>
  );
}

/**
 * One message, or the pictures of an album. It is drawn again only when it changed: a chat may hold
 * two thousand.
 */
export const Bubble = memo(
  function Bubble({ messages, first }: { messages: Message[]; first: boolean }) {
    const talk = useTalk();
    const message = messages[0];
    const album = messages.length > 1;
    const kind = message.media?.kind;
    const captions = useMemo(() => (album ? messages.filter(({ text }) => text) : []), [album, messages]);
    const words = album ? (captions.length === 1 ? captions[0] : undefined) : message.text ? message : undefined;
    const bare = !message.deleted && !message.quote && !message.text && !album && (kind === "sticker" || message.media?.round === true);
    const pictures = !message.deleted && (album || (kind !== undefined && PICTURES.has(kind) && !message.media?.round));
    const failed = messages.find(({ state }) => state === "failed");
    const named = talk.group && !message.mine && first;

    return (
      <div className="bubble-row wa-message" data-mine={message.mine} data-first={first} data-ids={messages.map(({ id }) => id).join(" ")}>
        <div className="wa-line" onContextMenu={(event) => talk.menu(message, event)}>
          <div
            className="bubble wa-bubble"
            data-mine={message.mine}
            data-kind={album ? "album" : kind}
            data-pictures={pictures}
            data-bare={bare}
            data-over={pictures && !words}
            onDoubleClick={() => !message.deleted && window.getSelection()?.isCollapsed && talk.reply(message)}
          >
            {named && (
              <button className="wa-from" data-colour={colourOf(message.from_id)} onClick={() => talk.person(message.from_id)}>
                {message.from}
              </button>
            )}
            {message.forwarded && !message.deleted && (
              <span className="wa-forwarded">
                <Forward size={13} />
                Forwarded
              </span>
            )}
            {message.quote && !message.deleted && (
              <button className="wa-quote" onClick={() => talk.jump(message.quote!.id)}>
                <QuoteWords quote={message.quote} />
              </button>
            )}
            {message.deleted ? (
              <em className="wa-quiet">
                <Ban size={14} />
                {message.mine ? "You deleted this message" : "This message was deleted"}
              </em>
            ) : album ? (
              <>
                <Album messages={messages} />
                {words && <span className="wa-text"><bdi>{formatted(words.text, { mentions: words.mentions, links: true })}</bdi></span>}
              </>
            ) : (
              <Body message={message} />
            )}
            <Meta message={messages.at(-1)!} />
          </div>
          {!message.deleted && !message.waiting && (
            <span className="wa-tools">
              <button aria-label="React" title="React" onClick={({ currentTarget }) => talk.emoji(message, under(currentTarget))}>
                <SmilePlus size={17} />
              </button>
              <button aria-label="More for this message" title="More" onClick={({ currentTarget }) => talk.menu(message, currentTarget)}>
                <ChevronDown size={17} />
              </button>
            </span>
          )}
        </div>
        {!message.deleted && <Reactions messages={messages} />}
        {failed && (
          <p className="wa-failed">
            <span>{failed.error ?? "Not sent."}</span>
            <button onClick={() => messages.forEach(({ id, state }) => state === "failed" && void call("whatsapp", "again", { chat: talk.chat, id }).catch(() => {}))}>
              <RotateCw size={13} />
              Send again
            </button>
          </p>
        )}
      </div>
    );
  },
  (before, now) => before.first === now.first && before.messages.length === now.messages.length && before.messages.every((message, index) => message === now.messages[index]),
);
