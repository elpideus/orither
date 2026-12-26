import type { Last, Media, NativeChat } from "./client.ts";

/** A chat's newest message in one line, for a list of chats. It always says something: a list with nothing there looks broken. */
export function said(last: Last): string {
  if (last.deleted) return last.mine ? "You deleted this message" : "This message was deleted";
  if (last.waiting) return "Waiting for this message";
  return last.text.trim().split("\n")[0] || last.elsewhere || carried(last.kind, last.name) || "Message";
}

/** The same with who said it, where nothing beside it shows that. */
export function saidBy({ last, kind }: Pick<NativeChat, "last" | "kind">): string {
  if (!last) return "";
  if (last.deleted) return said(last);
  if (last.mine) return `You: ${said(last)}`;
  return kind === "group" ? `${last.from}: ${said(last)}` : said(last);
}

/** What a message carries, in words. */
export function carried(kind: Media["kind"] | null | undefined, name?: string | null): string {
  switch (kind) {
    case "image":
      return "Photo";
    case "video":
      return "Video";
    case "gif":
      return "GIF";
    case "voice":
      return "Voice message";
    case "audio":
      return "Audio";
    case "sticker":
      return "Sticker";
    case "location":
      return "Location";
    case "contact":
      return "Contact";
    case "poll":
      return "Poll";
    case "document":
      return name || "Document";
    default:
      return "";
  }
}
