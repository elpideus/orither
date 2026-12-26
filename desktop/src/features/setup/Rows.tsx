import { Check, Minus, Smartphone, X } from "lucide-react";
import { useId } from "react";

import type { Row } from "./cable";

/** Rows that say the same thing are one block, which says it once. */
function together(rows: Row[]): Row[][] {
  const groups: Row[][] = [];
  for (const row of rows) {
    const last = groups.at(-1);
    if (last && row.detail && last[0].detail === row.detail) last.push(row);
    else groups.push([row]);
  }
  return groups;
}

/** What will happen is explained, and what is on already is not. */
const explained = (group: Row[]) => group[0].detail && group.some(({ state }) => state === "will");

/** What the setup is about to do. What may be left out has a tick of its own; what is on already stays on. */
export function Plan({ rows, skip, onSkip }: { rows: Row[]; skip: string[]; onSkip: (skip: string[]) => void }) {
  const id = useId();
  return (
    <div className="plan">
      {together(rows).map((group) => (
        <div key={group[0].id} className="plan-group" data-shared={group.length > 1}>
          {group.map((row) => {
            const off = row.state === "turned-off";
            const free = row.optional && row.state === "will";
            return (
              <label key={row.id}>
                <input
                  type="checkbox"
                  checked={!off && !skip.includes(row.id)}
                  disabled={!free}
                  aria-describedby={explained(group) ? `${id}-${group[0].id}` : undefined}
                  onChange={(event) => onSkip(event.target.checked ? skip.filter((one) => one !== row.id) : [...skip, row.id])}
                />
                <span>
                  {row.title}
                  {row.note && <small>{row.note}</small>}
                </span>
              </label>
            );
          })}
          {explained(group) && <p id={`${id}-${group[0].id}`}>{group[0].detail}</p>}
        </div>
      ))}
    </div>
  );
}

const SAID: Partial<Record<Row["state"], string>> = { asks: "The phone will ask you for this.", failed: "This did not work.", skipped: "Left out.", "turned-off": "Turned off on the phone." };

function Mark({ state }: { state: Row["state"] }) {
  switch (state) {
    case "now":
      return <span className="waiting" />;
    case "on":
    case "partly":
      return <Check size={16} />;
    case "asks":
      return <Smartphone size={16} />;
    case "failed":
      return <X size={16} />;
    case "skipped":
    case "turned-off":
      return <Minus size={16} />;
    default:
      return <span className="plan-dot" />;
  }
}

/** How far the setup is, or what came of it. */
export function Progress({ rows }: { rows: Row[] }) {
  return (
    <ul className="plan">
      {rows.map(({ id, title, state, note }) => (
        <li key={id} data-state={state}>
          <Mark state={state} />
          <span>
            {title}
            {(note ?? SAID[state]) && <small>{note ?? SAID[state]}</small>}
          </span>
        </li>
      ))}
    </ul>
  );
}
