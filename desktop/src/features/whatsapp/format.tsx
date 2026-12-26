import { invoke } from "@tauri-apps/api/core";
import type { MouseEvent, ReactNode } from "react";

/** A person a message names: what follows the "@" in its text, and what they are called. */
export interface Mention {
  user: string;
  name: string;
}

type Wrap = (match: RegExpExecArray, key: number, inside: (text: string) => ReactNode[]) => ReactNode;

const ADDRESS = /\bhttps?:\/\/[^\s<>"]+|\bwww\.[^\s<>"]+\.[^\s<>"]+/i;

const MARKS: [RegExp, Wrap][] = [
  [/```([\s\S]+?)```/, ([, text], key) => <pre key={key}>{text}</pre>],
  [/`([^`\n]+)`/, ([, text], key) => <code key={key}>{text}</code>],
  [/(?<![\w*])\*([^*\n]+)\*(?![\w*])/, ([, text], key, inside) => <strong key={key}>{inside(text)}</strong>],
  [/(?<![\w_])_([^_\n]+)_(?![\w_])/, ([, text], key, inside) => <em key={key}>{inside(text)}</em>],
  [/(?<![\w~])~([^~\n]+)~(?![\w~])/, ([, text], key, inside) => <s key={key}>{inside(text)}</s>],
];

const LINKS: [RegExp, Wrap] = [ADDRESS, ([found], key) => <Link key={key} found={found} />];

/** Opens a web page in the person's browser. */
export function openPage(address: string) {
  void invoke("plugin:opener|open_url", { url: address });
}

/** The full stop and the bracket after an address belong to the sentence. */
const trailing = (address: string) => /[.,;:!?'"*_~]*$/.exec(address)![0].length || (address.endsWith(")") && !address.includes("(") ? 1 : 0);

function Link({ found }: { found: string }) {
  const end = found.length - trailing(found);
  const shown = found.slice(0, end);
  const address = /^https?:/i.test(shown) ? shown : `https://${shown}`;
  const open = (event: MouseEvent) => {
    event.preventDefault();
    openPage(address);
  };
  return (
    <>
      <a href={address} title={address} onClick={open} onAuxClick={open} draggable={false}>
        {shown}
      </a>
      {found.slice(end)}
    </>
  );
}

/** Draws WhatsApp's own markup the way WhatsApp does; in a conversation, with links to follow and the people it names. */
export function formatted(text: string, { mentions = [], links = false }: { mentions?: Mention[]; links?: boolean } = {}): ReactNode[] {
  const people = mentions.map(({ user, name }): [RegExp, Wrap] => [
    new RegExp(`@${user.replace(/\W/g, "\\$&")}\\b`),
    (_, key) => (
      <span key={key} className="wa-mention">
        @{name}
      </span>
    ),
  ]);
  // Code first, then links: neither has marks inside.
  return marked(text, [...MARKS.slice(0, 2), ...(links ? [LINKS] : []), ...MARKS.slice(2), ...people]);
}

function marked(text: string, marks: [RegExp, Wrap][]): ReactNode[] {
  const nodes: ReactNode[] = [];
  let rest = text;
  while (rest) {
    let first: RegExpExecArray | undefined;
    let wrap: Wrap | undefined;
    for (const [pattern, wraps] of marks) {
      const match = pattern.exec(rest);
      if (match && (!first || match.index < first.index)) [first, wrap] = [match, wraps];
    }
    if (!first || !wrap) break;
    if (first.index) nodes.push(rest.slice(0, first.index));
    nodes.push(wrap(first, nodes.length, (inner) => marked(inner, marks)));
    rest = rest.slice(first.index + first[0].length);
  }
  if (rest) nodes.push(rest);
  return nodes;
}

const FEW_EMOJI = /^(?:\p{RGI_Emoji}\s*){1,3}$/v;

/** One to three emoji and nothing else, which WhatsApp draws large. */
export const onlyEmoji = (text: string) => text.length < 60 && FEW_EMOJI.test(text.trim());
