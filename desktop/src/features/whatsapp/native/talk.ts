import { createContext, useContext, type MouseEvent } from "react";

import type { Point } from "../../../ui/Menu";
import type { Message } from "../client";

/** What a message can ask of the conversation it is in. It stays the same object, so asking draws nothing again. */
export interface Talk {
  chat: string;
  group: boolean;
  /** Goes to a message, fetching what is before it if need be. */
  jump: (id: string) => void;
  /** Opens a picture or a video, large. */
  open: (id: string) => void;
  reply: (message: Message) => void;
  react: (message: Message, emoji: string) => void;
  /** Its context menu, where it was right-clicked, or under what opens it. */
  menu: (message: Message, where: MouseEvent | Element) => void;
  emoji: (message: Message, at: Point) => void;
  /** The voice message right after this one, if that is what comes next. */
  nextVoice: (id: string) => string | undefined;
  /** Opens the chat with someone. */
  person: (id: string) => void;
}

const Context = createContext<Talk | null>(null);
export const TalkProvider = Context.Provider;

export function useTalk(): Talk {
  const talk = useContext(Context);
  if (!talk) throw new Error("only inside a conversation");
  return talk;
}
