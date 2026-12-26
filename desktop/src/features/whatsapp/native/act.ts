import { TriangleAlert } from "lucide-react";

import { announce } from "../../../core/island";
import { call } from "../../../core/link";

/** Asks for something, and says so when it did not happen. */
export async function asked<T>(failed: string, method: string, body: object): Promise<T | undefined> {
  try {
    return await call<T>("whatsapp", method, body);
  } catch (error) {
    announce({ id: `whatsapp-${method}`, icon: TriangleAlert, title: failed, detail: String(error), tone: "problem", lasts: 8_000 });
  }
}

/** Does something, and says whether it happened. */
export const attempt = async (failed: string, method: string, body: object) => (await asked<unknown>(failed, method, body)) !== undefined;

/** Saves a message's file in Downloads. */
export const save = (chat: string, id: string) => attempt("Not saved", "save", { chat, id });

const HOUR = 3_600_000;
/** How long WhatsApp lets a message be changed, and deleted for everyone. */
export const EDIT_WITHIN = HOUR / 4;
export const DELETE_WITHIN = 60 * HOUR;
/** How many chats WhatsApp pins. */
export const PINNED = 3;

export const MUTES: [string, () => number][] = [
  ["For 8 hours", () => Date.now() + 8 * HOUR],
  ["For a week", () => Date.now() + 7 * 24 * HOUR],
  ["Always", () => -1],
];
