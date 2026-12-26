import { useEffect, useState } from "react";

import { call } from "../../../core/link";
import type { Media } from "../client";
import { readable } from "../readable";

/** A message with the words looked for. */
export interface Found {
  chat: string;
  title: string;
  id: string;
  at: number;
  from: string;
  mine: boolean;
  text: string;
  kind: Media["kind"] | null;
}

const SETTLES = 220;
/** One letter finds nearly everything. */
const LEAST = 2;

/** The messages with these words, newest first, once the typing settles; undefined until they are looked for. */
export function useFound(words: string, chat?: string): Found[] | undefined {
  const [found, setFound] = useState<Found[]>();
  const wanted = words.trim();
  useEffect(() => {
    if (wanted.length < LEAST) return setFound(undefined);
    let late = false;
    const timer = setTimeout(() => {
      call<{ found: Found[] }>("whatsapp", "search", { text: wanted, chat }).then(({ found }) => !late && setFound(readable(found)), () => {});
    }, SETTLES);
    return () => {
      late = true;
      clearTimeout(timer);
    };
  }, [wanted, chat]);
  return found;
}
