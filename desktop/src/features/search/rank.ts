/**
 * How well a name answers what was typed. Accents, case and punctuation do not count, a word may
 * be left half typed, and the first letters of the words will do: "citta", "g maps" and "gm" find
 * "Città" and "Google Maps".
 */

/** Something that can be found. */
export interface Subject {
  title: string;
  /** Other words it goes by, which count for less than its name. */
  also?: readonly string[];
  /** Numbers to call it on, found by any three digits in a row. */
  numbers?: readonly string[];
}

/** How a name matched, the best way first. Within one, what is used most comes first. */
export const TIER = { exact: 7, prefix: 6, words: 5, initials: 4, also: 3, inside: 2, letters: 1 } as const;

export interface Match {
  tier: number;
  /** Which letters of the title were typed, as [from, to) pairs. */
  marks: [number, number][];
}

/** A name with only its letters and digits, folded, and where each came from. */
interface Letters {
  text: string;
  from: number[];
  /** Where words start, in `text`. */
  starts: number[];
}

/** Letters that do not come apart into a plain letter and a mark. */
const FOLDED: Record<string, string> = { ß: "ss", æ: "ae", œ: "oe", ø: "o", đ: "d", ð: "d", ł: "l", ı: "i", þ: "th" };
/** Accents, and the vowel marks that Arabic and Hebrew are often written without. */
const MARKS = /[\u0300-\u036f\u0591-\u05c7\u064b-\u065f]/g;
const WORD = /[\p{L}\p{N}\p{M}]/u;
const IDEOGRAPH = /\p{Script=Han}/u;

function fold(character: string): string {
  const plain = character.normalize("NFKD").replace(MARKS, "").toLowerCase().replace(MARKS, "");
  return FOLDED[plain] ?? plain;
}

const isUpper = (character: string) => character !== character.toLowerCase();
const isDigit = (character: string) => /\p{N}/u.test(character);

function letters(title: string): Letters {
  let text = "";
  const from: number[] = [];
  const starts: number[] = [];
  let before = "";
  let at = 0;
  for (const character of title) {
    if (WORD.test(character)) {
      const hump = isUpper(character) && before !== "" && !isUpper(before);
      const turn = before !== "" && isDigit(character) !== isDigit(before);
      if (before === "" || hump || turn || IDEOGRAPH.test(character)) starts.push(text.length);
      for (const letter of fold(character)) {
        text += letter;
        from.push(at);
      }
      before = character;
    } else before = "";
    at += character.length;
  }
  return { text, from, starts };
}

/** A subject made ready to be searched many times. */
export interface Indexed {
  title: Letters;
  also: Letters[];
  numbers: string[];
}

export function index({ title, also = [], numbers = [] }: Subject): Indexed {
  return { title: letters(title), also: also.map(letters), numbers: numbers.map((number) => number.replace(/\D/g, "")) };
}

export interface Query {
  words: string[];
  joined: string;
  digits: string;
}

export function query(typed: string): Query {
  const words = typed
    .split(/[^\p{L}\p{N}\p{M}]+/u)
    .map((word) => [...word].map(fold).join(""))
    .filter(Boolean);
  const digits = typed.replace(/[\s()+./-]/g, "");
  return { words, joined: words.join(""), digits: /^\d{3,}$/.test(digits) ? digits : "" };
}

/** Joins the letters at `places` into as few marks as they make. */
function marksOf(from: number[], places: number[]): [number, number][] {
  const marks: [number, number][] = [];
  for (const place of [...new Set(places.map((place) => from[place]))].sort((a, b) => a - b)) {
    const last = marks.at(-1);
    if (last && last[1] === place) last[1] = place + 1;
    else marks.push([place, place + 1]);
  }
  return marks;
}

const run = (start: number, length: number) => Array.from({ length }, (_, offset) => start + offset);

/** Where each typed word starts a word of its own, or null if one does not. */
function wordStarts({ text, starts }: Letters, words: string[]): (number | undefined)[] {
  const taken = new Set<number>();
  return words.map((word) => {
    const start = starts.find((start) => !taken.has(start) && text.startsWith(word, start));
    if (start !== undefined) taken.add(start);
    return start;
  });
}

/** The letters in order, from the start of a word and close together. */
function scattered({ text, starts }: Letters, typed: string): number[] | null {
  const reach = typed.length * 2 + 2;
  let best: number[] | null = null;
  for (const start of starts) {
    if (text[start] !== typed[0]) continue;
    const places = [start];
    for (const letter of typed.slice(1)) {
      const next = text.indexOf(letter, places.at(-1)! + 1);
      if (next < 0) break;
      places.push(next);
    }
    if (places.length < typed.length || places.at(-1)! - start >= reach) continue;
    if (!best || places.at(-1)! - start < best.at(-1)! - best[0]) best = places;
  }
  return best;
}

/** How `subject` answers what was typed, or null if it does not. */
export function match({ words, joined, digits }: Query, { title, also, numbers }: Indexed): Match | null {
  if (!joined) return null;
  const { text, from, starts } = title;
  if (text === joined) return { tier: TIER.exact, marks: marksOf(from, run(0, text.length)) };
  if (text.startsWith(joined)) return { tier: TIER.prefix, marks: marksOf(from, run(0, joined.length)) };

  const found = wordStarts(title, words);
  const places = found.flatMap((start, at) => (start === undefined ? [] : run(start, words[at].length)));
  if (found.every((start) => start !== undefined)) return { tier: TIER.words, marks: marksOf(from, places) };

  const initials = starts.map((start) => text[start]).join("");
  const first = joined.length > 1 ? initials.indexOf(joined) : -1;
  if (first >= 0) return { tier: TIER.initials, marks: marksOf(from, starts.slice(first, first + joined.length)) };

  // The rest of the words may be among the others it goes by.
  const left = words.filter((_, at) => found[at] === undefined);
  if (left.every((word) => also.some((other) => wordStarts(other, [word])[0] !== undefined))) return { tier: TIER.also, marks: marksOf(from, places) };
  if (digits && numbers.some((number) => number.includes(digits))) return { tier: TIER.also, marks: [] };

  const inside = words.map((word) => (word.length > 1 ? text.indexOf(word) : -1));
  if (inside.every((start) => start >= 0)) return { tier: TIER.inside, marks: marksOf(from, inside.flatMap((start, at) => run(start, words[at].length))) };

  const loose = joined.length > 2 ? scattered(title, joined) : null;
  return loose && { tier: TIER.letters, marks: marksOf(from, loose) };
}

export interface Candidate<T> {
  item: T;
  indexed: Indexed;
  /** How much it is used, which decides between names that match equally well. */
  worth: number;
}

export interface Ranked<T> extends Match {
  item: T;
}

/** What answers best, best first. */
export function rank<T>(typed: Query, candidates: readonly Candidate<T>[], limit: number): Ranked<T>[] {
  const found: (Ranked<T> & Candidate<T>)[] = [];
  for (const candidate of candidates) {
    const matched = match(typed, candidate.indexed);
    if (matched) found.push({ ...candidate, ...matched });
  }
  const text = ({ indexed }: Candidate<T>) => indexed.title.text;
  found.sort((a, b) => b.tier - a.tier || b.worth - a.worth || text(a).length - text(b).length || (text(a) < text(b) ? -1 : 1));
  return found.slice(0, limit).map(({ item, tier, marks }) => ({ item, tier, marks }));
}

/** Names found by their start come before ones found by a middle, and those before scattered letters. */
const strength = (tier: number) => (tier > TIER.inside ? 2 : tier === TIER.inside ? 1 : 0);

/**
 * The kinds of result in their usual order, except that one found only by chance letters never
 * stands above one found by name: "marta" is a person first, though "Walmart" has "mart" in it.
 */
export function arrange<T extends { results: Match[] }>(groups: T[]): T[] {
  const best = ({ results }: T) => Math.max(...results.map(({ tier }) => strength(tier)));
  return groups.filter(({ results }) => results.length > 0).sort((a, b) => best(b) - best(a));
}
