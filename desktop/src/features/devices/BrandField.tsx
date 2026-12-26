import { useId, useRef, useState, type KeyboardEvent } from "react";

import { brandsLike } from "./brands";
import { BrandMark } from "./Mark";

/** A brand, typed or chosen from those that are known. */
export function BrandField({ id, value, onChange }: { id: string; value: string; onChange: (value: string) => void }) {
  const list = useId();
  const [open, setOpen] = useState(false);
  /** Whether the letters in the field were typed since the list opened: only then do they sift it. */
  const [typed, setTyped] = useState(false);
  const [at, setAt] = useState(-1);
  const options = useRef<HTMLDivElement>(null);
  const brands = brandsLike(typed ? value : "");
  const shown = open && brands.length > 0;

  const show = () => {
    const known = brandsLike("").findIndex(({ name }) => name.toLowerCase() === value.trim().toLowerCase());
    setTyped(false);
    setAt(known);
    setOpen(true);
    requestAnimationFrame(() => options.current?.children[known]?.scrollIntoView({ block: "center" }));
  };
  const pick = (name: string) => {
    onChange(name);
    setOpen(false);
  };
  const go = (to: number) => {
    const next = (to + brands.length) % brands.length;
    setAt(next);
    options.current?.children[next]?.scrollIntoView({ block: "nearest" });
  };
  const keys = (event: KeyboardEvent) => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (!shown) show();
      else go(at < 0 && event.key === "ArrowUp" ? brands.length - 1 : at + (event.key === "ArrowDown" ? 1 : -1));
    } else if (shown && event.key === "Enter" && brands[at]) {
      event.preventDefault();
      pick(brands[at].name);
    } else if (shown && event.key === "Escape") {
      // The dialog around it stays.
      event.preventDefault();
      setOpen(false);
    }
  };
  return (
    <div className="brand-field" onBlur={() => setOpen(false)}>
      <input
        id={id}
        className="field"
        role="combobox"
        aria-expanded={shown}
        aria-controls={list}
        aria-autocomplete="list"
        aria-activedescendant={shown && at >= 0 ? `${list}-${at}` : undefined}
        autoComplete="off"
        spellCheck={false}
        maxLength={80}
        value={value}
        onClick={() => !open && show()}
        onKeyDown={keys}
        onChange={(event) => {
          onChange(event.target.value);
          setTyped(true);
          setAt(-1);
          setOpen(true);
        }}
      />
      {shown && (
        <div ref={options} id={list} className="brand-list" role="listbox" aria-label="Brands">
          {brands.map(({ name }, index) => (
            <div key={name} id={`${list}-${index}`} className="menu-item" role="option" aria-selected={index === at} onPointerMove={() => setAt(index)} onPointerDown={(event) => event.preventDefault()} onClick={() => pick(name)}>
              <span>{name}</span>
              <BrandMark brand={name} size={16} most={56} />
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
