/** Part of a point: its words, and the page they lead to if they are a link. */
export interface Piece {
  text: string;
  address?: string;
}

const LINK = /\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g;

const plain = (text: string) => text.replace(/\*\*|`/g, "");

/** What a release brings, one point per line of its Markdown. Its headings are for GitHub. */
export function points(notes: string): Piece[][] {
  return notes
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line && !line.startsWith("#") && !line.startsWith("**Full"))
    .map((line) => pieces(line.replace(/^[-*]\s+/, "")));
}

function pieces(line: string): Piece[] {
  const found: Piece[] = [];
  let from = 0;
  for (const link of line.matchAll(LINK)) {
    found.push({ text: plain(line.slice(from, link.index)) }, { text: plain(link[1]), address: link[2] });
    from = link.index + link[0].length;
  }
  return [...found, { text: plain(line.slice(from)) }].filter((piece) => piece.text);
}
