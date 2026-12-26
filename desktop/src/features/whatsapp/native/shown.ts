import type { Message } from "../client.ts";

/** The part of a chat's messages the page has: always up to the newest. */
export interface Shown {
  /** Oldest first. */
  lines: Message[];
  /** Whether the computer has more before them. */
  more: boolean;
}

/** One that says the same stays the same object, so its bubble is not drawn again. */
function kept(before: Message[], now: Message[]): Message[] {
  const known = new Map(before.map((line) => [line.id, line]));
  return now.map((line) => {
    const old = known.get(line.id);
    return old && JSON.stringify(old) === JSON.stringify(line) ? old : line;
  });
}

/** Everything again, from the first one shown or from further back. */
export function replaced(shown: Shown | undefined, page: Shown): Shown {
  return { lines: kept(shown?.lines ?? [], page.lines), more: page.more };
}

export function withOlder(shown: Shown, page: Shown): Shown {
  const known = new Set(shown.lines.map(({ id }) => id));
  return { lines: [...page.lines.filter(({ id }) => !known.has(id)), ...shown.lines], more: page.more };
}

/** After the messages `asked` changed: those that `came` as they are now, and those that did not are gone. */
export function withChanged(shown: Shown, asked: string[], came: Message[]): Shown {
  const fresh = new Map(came.map((line) => [line.id, line]));
  const gone = new Set(asked.filter((id) => !fresh.has(id)));
  const lines = kept(shown.lines, shown.lines.filter(({ id }) => !gone.has(id)).map((line) => fresh.get(line.id) ?? line));
  const known = new Set(lines.map(({ id }) => id));
  for (const line of came) {
    if (known.has(line.id)) continue;
    // From before the first one shown: it comes with its page.
    if (shown.more && lines.length > 0 && line.at < lines[0].at) continue;
    const after = lines.findLastIndex(({ at }) => at <= line.at);
    lines.splice(after + 1, 0, line);
  }
  return { lines, more: shown.more };
}
