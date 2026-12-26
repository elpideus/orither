import { ArrowLeft, Search } from "lucide-react";
import { type KeyboardEvent, type ReactNode, type Ref, useEffect, useId, useMemo, useRef, useState } from "react";

import { Keys } from "../../ui/kit";
import { menuOf } from "../../ui/Menu";
import { act, useFound, useSuggested, type Group, type Thing } from "./things";
import "./search.css";

/** A name with the letters that were typed standing out. */
function Marked({ title, marks }: { title: string; marks: [number, number][] }) {
  const parts: ReactNode[] = [];
  let at = 0;
  for (const [from, to] of marks) {
    parts.push(title.slice(at, from), <mark key={from}>{title.slice(from, to)}</mark>);
    at = to;
  }
  return (
    <>
      {parts}
      {title.slice(at)}
    </>
  );
}

/**
 * The search field and what it finds: arrows choose, Enter opens, Alt+Enter does the other thing.
 * The focus never leaves the field, so typing always goes on.
 */
export function SearchBox({ field, placeholder, suggest = false, autoFocus, lead, tools, onTyped, onDone, onLeave }: {
  field?: Ref<HTMLInputElement>;
  placeholder: string;
  /** Shows something before anything is typed. */
  suggest?: boolean;
  autoFocus?: boolean;
  /** Before the field, and after it. */
  lead?: ReactNode;
  tools?: ReactNode;
  onTyped?: (typed: boolean) => void;
  /** Something was chosen. */
  onDone?: () => void;
  /** Escape, with nothing typed. */
  onLeave?: () => void;
}) {
  const id = useId();
  const [typed, setTyped] = useState("");
  const [person, setPerson] = useState<Thing>();
  const [at, setAt] = useState(0);
  const list = useRef<HTMLDivElement>(null);
  const found = useFound(person ? "" : typed);
  const suggested = useSuggested();

  const groups = useMemo<Group[]>(() => {
    if (person) return [{ title: person.title, results: (person.inside ?? []).map((item) => ({ item, tier: 0, marks: [] })) }];
    if (typed.trim()) return found;
    return suggest ? suggested : [];
  }, [person, typed, found, suggest, suggested]);
  const things = groups.flatMap(({ results }) => results.map(({ item }) => item));
  const chosen = things[Math.min(at, things.length - 1)];
  const searching = typed.trim() !== "" || person !== undefined;

  useEffect(() => onTyped?.(searching), [searching, onTyped]);
  useEffect(() => {
    list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
  }, [chosen?.id]);

  const type = (text: string) => {
    setTyped(text);
    setAt(0);
  };
  const leavePerson = () => {
    setPerson(undefined);
    setAt(0);
  };
  const pick = (thing: Thing | undefined, second = false) => {
    if (!thing) return;
    if (thing.inside) {
      setPerson(thing);
      setAt(0);
      return;
    }
    act(thing, second);
    setPerson(undefined);
    type("");
    onDone?.();
  };

  const keys = (event: KeyboardEvent) => {
    const last = things.length - 1;
    if (event.key === "ArrowDown") setAt(at >= last ? 0 : at + 1);
    else if (event.key === "ArrowUp") setAt(at <= 0 ? last : at - 1);
    else if (event.key === "PageDown") setAt(Math.min(at + 6, last));
    else if (event.key === "PageUp") setAt(Math.max(at - 6, 0));
    else if (event.key === "Enter") pick(chosen, event.altKey);
    else if ((event.key === "Escape" || (event.key === "Backspace" && typed === "")) && person) leavePerson();
    else if (event.key === "Escape" && typed) type("");
    else if (event.key === "Escape") onLeave?.();
    else return;
    event.preventDefault();
    event.stopPropagation();
  };

  return (
    <div className="find" onKeyDown={keys}>
      <div className="find-head">
        {lead}
        <label className="find-field">
          <Search size={18} />
          <input
            ref={field}
            type="text"
            role="combobox"
            aria-expanded={things.length > 0}
            aria-controls={`${id}-list`}
            aria-activedescendant={chosen ? `${id}-${chosen.id}` : undefined}
            aria-autocomplete="list"
            aria-label="Search"
            placeholder={person ? `What to do with ${person.title}` : placeholder}
            value={person ? "" : typed}
            readOnly={person !== undefined}
            autoFocus={autoFocus}
            autoComplete="off"
            spellCheck={false}
            onChange={(event) => type(event.target.value)}
          />
        </label>
        {tools}
      </div>
      <div className="find-list" id={`${id}-list`} role="listbox" aria-label="Results" ref={list} hidden={things.length === 0}>
        {groups.map(({ title, results }) => (
          <div key={title} role="group" aria-label={title}>
            <p className="find-group">
              {person && (
                <button type="button" className="icon-button" aria-label="Back to the results" tabIndex={-1} onClick={leavePerson}>
                  <ArrowLeft size={15} />
                </button>
              )}
              {title}
            </p>
            {results.map(({ item, marks }) => {
              const selected = item === chosen;
              return (
                <div
                  key={item.id}
                  id={`${id}-${item.id}`}
                  className="found"
                  role="option"
                  aria-selected={selected}
                  onPointerMove={() => !selected && setAt(things.indexOf(item))}
                  onPointerDown={(event) => event.preventDefault()}
                  onClick={(event) => pick(item, event.altKey)}
                  {...menuOf(item.title, () => [{ label: item.verb, keys: "Enter", run: () => pick(item) }, item.second && { label: item.second.verb, keys: "Alt+Enter", run: () => pick(item, true) }])}
                >
                  {item.picture}
                  <span className="found-title">
                    <Marked title={item.title} marks={marks} />
                  </span>
                  {item.detail && <span className="found-detail">{item.detail}</span>}
                  {selected && (
                    <span className="found-does">
                      {item.second && (
                        <button
                          type="button"
                          tabIndex={-1}
                          onClick={(event) => {
                            event.stopPropagation();
                            pick(item, true);
                          }}
                        >
                          {item.second.verb}
                          <Keys>Alt ↵</Keys>
                        </button>
                      )}
                      <span>
                        {item.verb}
                        <Keys>↵</Keys>
                      </span>
                    </span>
                  )}
                </div>
              );
            })}
          </div>
        ))}
      </div>
      {searching && things.length === 0 && <p className="find-none">Nothing found for “{typed.trim()}”.</p>}
    </div>
  );
}
