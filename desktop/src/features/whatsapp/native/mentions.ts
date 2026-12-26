/** Someone in a group, as its details name them. */
export interface Person {
  id: string;
  name: string;
  number: string | null;
  admin: boolean;
  me: boolean;
}

/** The "@…" being typed right before the cursor, without the "@", or null. */
export function naming(text: string, cursor: number): string | null {
  return /(?:^|\s)@([^\s@]{0,30})$/.exec(text.slice(0, cursor))?.[1] ?? null;
}

/** Without its accents and capitals, for looking something up. */
export const plain = (text: string) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/** The people a few letters may mean, those whose name starts with them first. */
export function meant(people: Person[], letters: string): Person[] {
  const wanted = plain(letters);
  const starts = ({ name }: Person) => plain(name).split(/\s+/).some((word) => word.startsWith(wanted));
  const others = people.filter(({ me }) => !me);
  return [...others.filter(starts), ...others.filter((person) => !starts(person) && plain(person.name).includes(wanted))];
}

/** A text as WhatsApp wants it: each person named by what comes before the @ of their id, and those ids. */
export function named(text: string, chosen: Map<string, string>): { text: string; mentions: string[] } {
  const mentions: string[] = [];
  // The longest names first: "@Ann" is the start of "@Anna" too.
  for (const [name, id] of [...chosen].sort(([a], [b]) => b.length - a.length)) {
    const spoken = `@${name}`;
    if (!text.includes(spoken)) continue;
    text = text.replaceAll(spoken, `@${id.split(/[@:]/)[0]}`);
    mentions.push(id);
  }
  return { text, mentions };
}

/** The other way round: the text of a message with the people it names by their names, as it is written again. */
export function spelled(text: string, mentions: { user: string; name: string; id: string }[]): { text: string; chosen: Map<string, string> } {
  const chosen = new Map(mentions.map(({ name, id }) => [name, id]));
  return { text: mentions.reduce((text, { user, name }) => text.replaceAll(`@${user}`, `@${name}`), text), chosen };
}
