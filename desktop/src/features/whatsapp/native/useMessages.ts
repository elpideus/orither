import { useCallback, useEffect, useRef, useState } from "react";

import { call, useNotice, type Remote } from "../../../core/link";
import type { Message, Updated } from "../client";
import { readable } from "../readable";
import type { Unread } from "./rows";
import { replaced, withChanged, withOlder, type Shown } from "./shown";

interface Page extends Shown {
  unread_from: string | null;
}

/** A chat's messages, kept up to date: only those that changed are asked for again. */
export function useMessages(chat: string, waiting: number) {
  const [shown, setShown] = useState<Shown>();
  /** Why there is nothing to show yet. */
  const [error, setError] = useState<string>();
  const [unread, setUnread] = useState<Unread | null>(null);
  const latest = useRef(shown);
  // One question after another, so that an older answer never comes last.
  const turn = useRef<Promise<unknown>>(Promise.resolve());

  const ask = useCallback(
    (want: () => object | null, then: (page: Page) => Shown) => {
      const asking = turn.current.then(async () => {
        const wanted = want();
        if (!wanted) return;
        const page = readable(await call<Page>("whatsapp", "messages", { chat, ...wanted }));
        latest.current = then(page);
        setShown(latest.current);
        setError(undefined);
      });
      turn.current = asking.catch((error: unknown) => void (latest.current || setError(String(error))));
      return turn.current;
    },
    [chat],
  );

  const load = useCallback(() => {
    setError(undefined);
    void ask(() => ({}), (page) => {
      if (page.unread_from && waiting > 0) setUnread({ from: page.unread_from, count: waiting });
      return replaced(undefined, page);
    });
  }, [ask]);
  useEffect(load, [load]);

  useNotice<Updated>("whatsapp", "updated", ({ chats, all }) => {
    const changed = chats.find(({ id }) => id === chat);
    if (!all && !changed) return;
    const lines = all ? null : (changed?.lines ?? null);
    if (lines?.length === 0) return;
    if (lines) void ask(() => ({ ids: lines }), (page) => (latest.current ? withChanged(latest.current, lines, page.lines) : page));
    else void ask(() => ({ around: latest.current?.lines[0]?.id }), (page) => replaced(latest.current, page));
  });

  const older = useCallback(
    () =>
      ask(
        () => (latest.current?.more ? { before: latest.current.lines[0].id } : null),
        (page) => (latest.current ? withOlder(latest.current, page) : page),
      ),
    [ask],
  );
  /** Everything from a message on, for one from before those shown. */
  const reach = useCallback(
    (id: string) =>
      ask(
        () => (latest.current?.lines.some((line: Message) => line.id === id) ? null : { around: id }),
        (page) => replaced(latest.current, page),
      ),
    [ask],
  );
  const lines: Remote<Message[]> = { data: shown?.lines, error, loading: !shown && !error, at: undefined, away: false, reload: load };
  return { shown, lines, unread, older, reach, seen: useCallback(() => setUnread(null), []) };
}
