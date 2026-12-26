import { kindName } from "./kinds.ts";

/** A file or folder on the phone. */
export interface Entry {
  name: string;
  path: string;
  folder: boolean;
  size: number;
  modified: number;
  mime: string | null;
}

export interface Order {
  by: "name" | "size" | "modified" | "kind";
  down: boolean;
}

/** Names as people sort them: "2" before "10", and accents and case aside. */
export const names = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

/** Folders first, then files, each in the order asked for. Folders have no size and are all of one kind, so there they go by name. */
export function arranged(entries: Entry[], { by, down }: Order): Entry[] {
  const compare = (a: Entry, b: Entry) => {
    if (a.folder !== b.folder) return a.folder ? -1 : 1;
    const byName = names.compare(a.name, b.name);
    if (by === "name") return down ? -byName : byName;
    if (a.folder && by !== "modified") return byName;
    if (by === "kind") return names.compare(kindName(a), kindName(b)) * (down ? -1 : 1) || byName;
    return (a[by] - b[by]) * (down ? -1 : 1) || byName;
  };
  return [...entries].sort(compare);
}
