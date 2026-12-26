import { endingOf, kindOf } from "../viewer/kind.ts";
import type { Entry } from "./sort.ts";

const APP = "application/vnd.android.package-archive";
const PACKED = new Set(["zip", "rar", "7z", "tar", "gz", "bz2", "xz", "zst", "tgz"]);

/** What people call a file of this kind. */
export function kindName(entry: Pick<Entry, "name" | "mime" | "folder">): string {
  if (entry.folder) return "Folder";
  const { name, mime } = entry;
  const ending = endingOf(name);
  if (mime === APP || ending === "apk") return "App";
  if (PACKED.has(ending)) return "Archive";
  const kind = kindOf(entry);
  if (kind === "pages") return "PDF";
  if (kind === "words") return "Text";
  if (kind !== "other") return { picture: "Picture", video: "Video", sound: "Sound" }[kind];
  return ending && ending.length <= 6 ? `${ending.toUpperCase()} file` : "File";
}
