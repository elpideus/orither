/** What came of an answer, as the computer tells it. */
export type Outcome = { is: "sent" } | { is: "refused"; why: string } | { is: "unknown" };

/** What somebody types to one conversation, until it is sent. */
export interface Answer {
  text: string;
  sending: boolean;
  problem?: string;
  /** What may have been sent without the phone saying so, and how many of the person's texts said just that before. */
  unsure?: { text: string; before: number };
}

export const NOTHING: Answer = { text: "", sending: false };
export const UNSURE = "Your phone didn't say whether this was sent. Look there before you send it again.";

/** The words change, and what went wrong stays to be read until they are sent. */
export const written = (answer: Answer, text: string): Answer => (answer.sending ? answer : { ...answer, text });

/** Why a conversation cannot be answered from here, by the phone's word for it, and whether its last text has a code: Android hides that notification from Orither. */
export const whyNot = (why?: string, code = false) =>
  why === "number"
    ? "Answer this one on your phone: its notification doesn't say which number it is from."
    : code
      ? "Answer this one on your phone. Newer Androids don't let other apps answer a text with a sign-in code."
      : "You can answer here while the text's notification is on your phone. Answer this one on the phone.";

export const canSend = ({ text, sending }: Answer) => !sending && text.trim() !== "";

const same = (mine: string[], text: string) => mine.filter((one) => one.trim() === text.trim()).length;

/**
 * After sending `text`, when `mine` were the person's own texts there, as far as they had loaded.
 * What was typed goes only once it is sent for certain.
 */
export function settled(text: string, mine: string[] | undefined, outcome: Outcome): Answer {
  if (outcome.is === "sent") return NOTHING;
  if (outcome.is === "refused") return { text, sending: false, problem: outcome.why };
  return { text, sending: false, problem: UNSURE, unsure: mine && { text, before: same(mine, text) } };
}

/** The conversation as the phone shows it now: a text that was sent after all needs no sending again. */
export function lookedAt(answer: Answer, mine: string[] | undefined): Answer {
  const { unsure, text } = answer;
  if (!unsure || !mine || answer.sending || same(mine, unsure.text) <= unsure.before) return answer;
  return text === unsure.text ? NOTHING : { text, sending: false };
}
