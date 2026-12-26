import { Changes } from "./Changes";

/** How much of a chat waits to be read, the same in every list: the number, or a dot where it is only marked. */
export function Unread({ count, marked = false, muted = false }: { count: number; marked?: boolean; muted?: boolean }) {
  if (count === 0) return marked ? <span className="unread" data-dot="true" data-muted={muted} role="img" aria-label="Marked unread" /> : null;
  return (
    <span className="unread num" data-muted={muted} role="img" aria-label={`${count} unread`}>
      <Changes to={count > 99 ? "99+" : count} />
    </span>
  );
}
