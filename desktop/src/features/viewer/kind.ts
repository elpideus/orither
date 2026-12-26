/** Something on the phone that can be looked at. */
export interface Shown {
  /** The one it is, among those shown together. */
  id: string;
  name: string;
  mime: string | null;
  /** In bytes. A phone with an older Orither does not say it for its photos. */
  size?: number;
  date: number;
  /** How long a video is, in seconds, where the phone says so. */
  lasts?: number;
  /** The phone it is on, which stays the one it is asked of. */
  phone: string | undefined;
  /** What sends its bytes. */
  source: { feature: "gallery" | "files"; method: "original" | "read"; body: object };
  /** Where its small picture is, if it has one. */
  small?: string;
}

/** What it is shown as. */
export type Kind = "picture" | "video" | "sound" | "pages" | "words" | "other";

/** Files of words that a phone has no kind for, or one that does not say so. */
const WORDS = new Set(["txt", "md", "log", "csv", "tsv", "json", "xml", "yml", "yaml", "toml", "ini", "conf", "cfg", "properties", "srt", "vtt", "html", "htm", "css", "js", "ts", "tsx", "jsx", "kt", "kts", "java", "py", "rs", "c", "h", "cpp", "sh", "sql", "gpx", "ics", "vcf", "tex"]);
const PICTURES = new Set(["jpg", "jpeg", "png", "gif", "webp", "bmp", "heic", "heif", "avif", "dng", "svg", "ico"]);
const VIDEOS = new Set(["mp4", "m4v", "mov", "mkv", "webm", "3gp", "avi"]);
const SOUNDS = new Set(["mp3", "m4a", "aac", "ogg", "oga", "opus", "flac", "wav", "amr", "wma"]);

export const endingOf = (name: string) => /\.([^.]+)$/.exec(name)?.[1].toLowerCase() ?? "";

export function kindOf({ name, mime }: { name: string; mime: string | null }): Kind {
  const ending = endingOf(name);
  const family = mime?.split("/", 1)[0];
  if (family === "image") return "picture";
  if (family === "video") return "video";
  if (family === "audio") return "sound";
  if (mime === "application/pdf" || ending === "pdf") return "pages";
  // Android takes "ts" for a video, and says nothing of most files of words.
  if (family === "text" || WORDS.has(ending)) return "words";
  if (mime) return "other";
  return PICTURES.has(ending) ? "picture" : VIDEOS.has(ending) ? "video" : SOUNDS.has(ending) ? "sound" : "other";
}

/** Whether a picture is of a kind that no browser engine shows here, so that the phone has to make another of it. */
export const needsPhone = ({ name, mime }: { name: string; mime: string | null }) => /hei[cf]|dng|raw|tiff/.test(mime ?? "") || ["heic", "heif", "dng"].includes(endingOf(name));
