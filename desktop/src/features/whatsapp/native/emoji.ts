/** One of the package's entries, as far as it is read here. */
interface Entry {
  unicode: string;
  label: string;
  tags?: string[];
  group?: number;
  order?: number;
}

export interface Emoji {
  emoji: string;
  name: string;
  words: string;
}

export interface Group {
  title: string;
  emoji: Emoji[];
}

/** WhatsApp's groups, by the numbers Unicode's have. The second is made of parts, not emoji. */
const TITLES: [number, string][] = [
  [0, "Smileys"],
  [1, "People"],
  [3, "Animals and nature"],
  [4, "Food and drink"],
  [5, "Travel and places"],
  [6, "Activities"],
  [7, "Objects"],
  [8, "Symbols"],
  // Windows draws flags as two letters.
  ...(navigator.userAgent.includes("Windows") ? [] : ([[9, "Flags"]] as [number, string][])),
];

let groups: Promise<Group[]> | undefined;

/** Every emoji with its English names, read when first wanted: it is half a megabyte. */
export function emojiGroups(): Promise<Group[]> {
  groups ??= import("emojibase-data/en/compact.json").then(({ default: all }) =>
    TITLES.map(([number, title]) => ({
      title,
      emoji: (all as Entry[])
        .filter(({ group }) => group === number)
        .sort((a, b) => (a.order ?? 0) - (b.order ?? 0))
        .map(({ unicode, label, tags }) => ({ emoji: unicode, name: label, words: [label, ...(tags ?? [])].join(" ").toLowerCase() })),
    })),
  );
  return groups;
}

const RECENT = "whatsapp-emoji";
const KEPT = 24;
export const USUAL = ["👍", "❤️", "😂", "😮", "😢", "🙏"];

export function recentEmoji(): string[] {
  try {
    return JSON.parse(localStorage.getItem(RECENT) ?? "[]") as string[];
  } catch {
    return [];
  }
}

export function usedEmoji(emoji: string) {
  localStorage.setItem(RECENT, JSON.stringify([emoji, ...recentEmoji().filter((one) => one !== emoji)].slice(0, KEPT)));
}
