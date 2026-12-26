const dayFormat = new Intl.DateTimeFormat(undefined, { weekday: "long", day: "numeric", month: "long" });
const yearFormat = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "long", year: "numeric" });
const timeFormat = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });

export const time = (at: number) => timeFormat.format(new Date(at));

/** "Today", "Yesterday", "Tuesday 3 November", or "3 November 2024". */
export function day(at: number): string {
  const date = new Date(at);
  const today = new Date();
  const yesterday = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1);
  if (date.toDateString() === today.toDateString()) return "Today";
  if (date.toDateString() === yesterday.toDateString()) return "Yesterday";
  return (date.getFullYear() === today.getFullYear() ? dayFormat : yearFormat).format(date);
}

/** When someone was last online, as WhatsApp says it. */
export function lastSeen(at: number): string {
  const said = day(at);
  return `last seen ${said === "Today" || said === "Yesterday" ? said.toLowerCase() : said} at ${time(at)}`;
}

/** "24 hours", "7 days": how long messages stay in a chat where they disappear. */
export function staying(seconds: number): string {
  const days = Math.round(seconds / 86_400);
  return days <= 1 ? "24 hours" : `${days} days`;
}
