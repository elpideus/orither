import type { Message } from "../client.ts";

/** What a conversation shows, one under another. */
export type Row =
  | { kind: "day"; key: string; at: number }
  | { kind: "unread"; key: string; count: number }
  | { kind: "message"; key: string; message: Message; first: boolean }
  | { kind: "album"; key: string; messages: Message[]; first: boolean };

/** The first message that was unread when the chat was opened, and how many there were. */
export interface Unread {
  from: string;
  count: number;
}

const MINUTE = 60_000;
/** Messages of one person this close together are drawn as one group. */
const TOGETHER = 10 * MINUTE;
/** Pictures of one person this close together, with nothing in between, are one album. */
const ALBUM = 5 * MINUTE;

const picture = ({ media, deleted }: Message) => !deleted && (media?.kind === "image" || (media?.kind === "video" && !media.round));

/** A picture with nothing said about it, that WhatsApp put in no album. */
const loose = (message: Message) =>
  picture(message) && message.album === null && !message.text && !message.quote && message.state !== "failed";

const sameSender = (a: Message, b: Message) => a.mine === b.mine && a.from_id === b.from_id;

/** The rows of a chat: its days, where the unread ones start, its messages, and its pictures sent together as albums. */
export function rowsOf(messages: Message[], unread: Unread | null): Row[] {
  const rows: Row[] = [];
  const albums = new Map<string, Message[]>();
  let before: Message | undefined;
  let day = "";
  // The pictures the next one may join.
  let open: Message[] | null = null;
  for (const message of messages) {
    const here = new Date(message.at).toDateString();
    const newDay = here !== day;
    if (newDay) rows.push({ kind: "day", key: `day-${here}`, at: message.at });
    day = here;
    const firstUnread = message.id === unread?.from;
    if (firstUnread) rows.push({ kind: "unread", key: "unread", count: unread.count });

    const marked = message.album !== null && picture(message) ? albums.get(message.album) : undefined;
    const last = open?.at(-1);
    const joins = last && !newDay && !firstUnread && loose(message) && sameSender(last, message) && message.at - last.at <= ALBUM;
    if (marked) marked.push(message);
    else if (joins) open?.push(message);
    else {
      const first = newDay || firstUnread || !before || !sameSender(before, message) || message.at - before.at > TOGETHER;
      const messages = [message];
      rows.push({ kind: "album", key: message.id, messages, first });
      if (message.album !== null && picture(message)) albums.set(message.album, messages);
      open = loose(message) ? messages : null;
    }
    before = message;
  }
  return rows.map((row) => (row.kind === "album" && row.messages.length === 1 ? { kind: "message", key: row.key, message: row.messages[0], first: row.first } : row));
}
