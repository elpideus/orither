import { Check, ChevronsUpDown, Copy, Search as SearchIcon, UserRound, UsersRound, X, type LucideIcon } from "lucide-react";
import { AnimatePresence } from "motion/react";
import { type ButtonHTMLAttributes, type ReactNode, type Ref, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { initial } from "../core/initial";
import { call, usePhone, type Remote } from "../core/link";
import { Back } from "./Back";
import { Menu, MenuItem, moveFocus } from "./Menu";
import { useBroken } from "./useBroken";
import { useLeaving } from "./useLeaving";

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & { ref?: Ref<HTMLButtonElement> };

export function Button({ kind, size, className, ...props }: ButtonProps & { kind?: "primary" | "danger" | "quiet"; size?: "large" }) {
  return <button type="button" className={className ? `button ${className}` : "button"} data-kind={kind} data-size={size} {...props} />;
}

export function IconButton({ icon: Icon, label, active, size = 17, ...props }: ButtonProps & { icon: LucideIcon; label: string; active?: boolean; size?: number }) {
  return (
    <button type="button" className="icon-button" data-active={active} aria-label={label} title={label} {...props}>
      <Icon size={size} />
    </button>
  );
}

/** The check takes the copy icon's place, so the button never changes width. */
export function CopyButton({ text, label = "Copy", kind, children = label }: { text: string; label?: string; kind?: "primary" | "quiet"; children?: ReactNode }) {
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const copy = () => {
    void call("clipboard", "copy", { text });
    setCopied(true);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setCopied(false), 1400);
  };
  return (
    <Button kind={kind} onClick={copy} aria-label={copied ? "Copied" : label}>
      <span className="copy-icon" data-done={copied}>
        <Copy size={15} />
        <Check size={15} />
      </span>
      {children}
    </Button>
  );
}

export function Empty({ icon: Icon, title, children }: { icon?: LucideIcon; title: string; children?: ReactNode }) {
  return (
    <div className="empty">
      {Icon && <Icon size={28} />}
      {title && <h3>{title}</h3>}
      {children}
    </div>
  );
}

export function Avatar({ name, src, group, size = 36 }: { name: string; src?: string; group?: boolean; size?: number }) {
  const [broken, failed] = useBroken();
  return (
    <span className="avatar" aria-hidden="true" style={{ width: size, height: size, fontSize: size * 0.4 }}>
      {src && !broken ? <img src={src} alt="" loading="lazy" onError={failed} /> : group ? <UsersRound size={size * 0.48} strokeWidth={1.75} /> : (initial(name) ?? <UserRound size={size * 0.48} strokeWidth={1.75} />)}
    </span>
  );
}

const shortTime = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });
const shortDate = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short" });

/** "14:32" today, "3 Nov" any other day. */
export function when(milliseconds: number): string {
  const date = new Date(milliseconds);
  const today = date.toDateString() === new Date().toDateString();
  return (today ? shortTime : shortDate).format(date);
}

export function bytes(size: number): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  const unit = Math.min(Math.floor(Math.log(Math.max(size, 1)) / Math.log(1024)), units.length - 1);
  const value = size / 1024 ** unit;
  return `${value.toFixed(value < 10 && unit > 0 ? 1 : 0)} ${units[unit]}`;
}

/** "4:07", or "1:02:33" past the hour. */
export function clock(seconds: number): string {
  const whole = Math.max(0, Math.floor(seconds));
  const [hours, minutes, rest] = [Math.floor(whole / 3600), Math.floor((whole % 3600) / 60), whole % 60];
  const pad = (value: number) => String(value).padStart(2, "0");
  return hours ? `${hours}:${pad(minutes)}:${pad(rest)}` : `${minutes}:${pad(rest)}`;
}

export function Toggle({ on, label, onChange, disabled }: { on: boolean; label: string; onChange: (on: boolean) => void; disabled?: boolean }) {
  return (
    <button
      type="button"
      className="toggle"
      role="switch"
      aria-checked={on}
      aria-label={label}
      disabled={disabled}
      onClick={(event) => {
        event.stopPropagation();
        onChange(!on);
      }}
    />
  );
}

export function Search({ value, onChange, placeholder = "Search", autoFocus }: { value: string; onChange: (value: string) => void; placeholder?: string; autoFocus?: boolean }) {
  return (
    <label className="search">
      <SearchIcon size={15} />
      <input
        className="field"
        type="search"
        placeholder={placeholder}
        value={value}
        autoFocus={autoFocus}
        spellCheck={false}
        onChange={(event) => onChange(event.target.value)}
        onKeyDown={(event) => {
          if (event.key !== "Escape" || !value) return;
          event.preventDefault();
          onChange("");
        }}
      />
    </label>
  );
}

/** Keys as they are written on the keyboard: "Ctrl K". */
export function Keys({ children }: { children: string }) {
  return (
    <span className="keys" aria-hidden="true">
      {children.split(" ").map((key) => (
        <kbd key={key} className="key">
          {key}
        </kbd>
      ))}
    </span>
  );
}

/** A page's one line: the way back, its name, and its tools at the right. */
export function PageHead({ title, back = true, children }: { title: ReactNode; /** "off" while the page has to be left by its own buttons. */ back?: boolean | "off"; children?: ReactNode }) {
  return (
    <header className="page-head">
      {back && <Back off={back === "off"} />}
      <h1>{title}</h1>
      <span className="spacer" />
      {children}
    </header>
  );
}

/** A calm line about something off or away, with the one button that changes it. */
export function Notice({ children, action, picture }: { children: ReactNode; action?: ReactNode; /** Of what it is about. */ picture?: ReactNode }) {
  return (
    <div className="notice" role="status">
      {picture}
      <div>{children}</div>
      {action}
    </div>
  );
}

/** A group of settings under one heading. */
export function Group({ title, note, children }: { title?: string; note?: ReactNode; children: ReactNode }) {
  const id = useId();
  return (
    <section className="settings-group" aria-labelledby={title ? id : undefined}>
      {title && <h3 id={id}>{title}</h3>}
      {note && <p>{note}</p>}
      <div className="settings-options">{children}</div>
    </section>
  );
}

/** One setting: its name, a line about it, and its control at the right. */
export function Option({ title, detail, children, ...props }: { title: ReactNode; detail?: ReactNode; children?: ReactNode; ref?: Ref<HTMLDivElement>; "data-found"?: boolean; "data-now"?: boolean }) {
  return (
    <div className="option" {...props}>
      <strong>{title}</strong>
      {detail && <p>{detail}</p>}
      {children && <div className="settings-state">{children}</div>}
    </div>
  );
}

/** Whether something has taken long enough to say so. */
export function useSlow(waiting: boolean, after = 300): boolean {
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    setSlow(false);
    if (!waiting) return;
    const timer = setTimeout(() => setSlow(true), after);
    return () => clearTimeout(timer);
  }, [waiting, after]);
  return slow;
}

export function Skeleton({ shape = "rows", count = 8 }: { shape?: "rows" | "tiles"; count?: number }) {
  return (
    <div className="skeleton" data-shape={shape} role="status" aria-label="Loading">
      {Array.from({ length: count }, (_, index) => (
        <span key={index} />
      ))}
    </div>
  );
}

/** Shows what came back from the phone, or why nothing did, without a flash of loading for quick answers. */
export function Loaded<T>({ remote, title, shape, children }: { remote: Remote<T>; /** The page's title, where only what is loaded has one. */ title?: string; shape?: "rows" | "tiles"; children: (data: T) => ReactNode }) {
  const phone = usePhone();
  const missing = remote.data === undefined;
  const slow = useSlow(missing && !remote.error && !remote.away);
  if (remote.data !== undefined) return children(remote.data);
  return (
    <>
      {title && <PageHead title={title} />}
      {remote.away ? (
        <Empty title={`${phone?.device.name ?? "Your phone"} is not connected`}>
          <p>This shows as soon as it is back. Orither connects by itself.</p>
        </Empty>
      ) : remote.error ? (
        <Empty title="That didn't work">
          <p>{remote.error}</p>
          <Button onClick={remote.reload}>Try again</Button>
        </Empty>
      ) : slow ? (
        <Skeleton shape={shape} />
      ) : (
        <div className="empty" />
      )}
    </>
  );
}

interface Choice<T extends string> {
  value: T;
  label: string;
}

/** A choice of a few that are all worth seeing at once. */
export function Segmented<T extends string>({ label, value, options, onChange }: { label: string; /** Null while it is none of them. */ value: T | null; options: readonly Choice<T>[]; onChange: (value: T) => void }) {
  const group = useRef<HTMLDivElement>(null);
  const mark = useRef<HTMLSpanElement>(null);
  const names = options.map((option) => option.label).join("\n");
  useLayoutEffect(() => {
    const place = () => {
      const chosen = group.current?.querySelector<HTMLElement>('[aria-checked="true"]');
      const element = mark.current!;
      element.hidden = !chosen;
      if (!chosen) return void delete element.dataset.glides;
      element.style.setProperty("--from", `${chosen.offsetLeft - element.offsetLeft}px`);
      element.style.setProperty("--to", `${chosen.offsetLeft - element.offsetLeft + chosen.offsetWidth}px`);
      // It is there at once the first time.
      element.getBoundingClientRect();
      element.dataset.glides = "true";
    };
    place();
    const sizes = new ResizeObserver(place);
    sizes.observe(group.current!);
    return () => sizes.disconnect();
  }, [value, names]);
  return (
    <div ref={group} className="segments" role="radiogroup" aria-label={label} onKeyDown={(event) => moveFocus(event, { next: ["ArrowRight", "ArrowDown"], back: ["ArrowLeft", "ArrowUp"] })?.click()}>
      <span ref={mark} className="segments-mark" aria-hidden="true" />
      {options.map((option, index) => (
        <button key={option.value} type="button" role="radio" aria-checked={option.value === value} tabIndex={option.value === value || (value === null && index === 0) ? 0 : -1} onClick={() => onChange(option.value)}>
          {option.label}
        </button>
      ))}
    </div>
  );
}

/** A choice from a list that opens. */
export function Select<T extends string>({ label, value, options, onChange, disabled }: { label: string; value: T; options: readonly Choice<T>[]; onChange: (value: T) => void; disabled?: boolean }) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const chosen = options.find((option) => option.value === value);
  return (
    <>
      <button
        ref={button}
        type="button"
        className="select"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={`${label}: ${chosen?.label ?? ""}`}
        disabled={disabled}
        onClick={() => setOpen(!open)}
        onKeyDown={(event) => {
          if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
          event.preventDefault();
          setOpen(true);
        }}
      >
        <span>{chosen?.label}</span>
        <ChevronsUpDown size={14} />
      </button>
      <Menu open={open} onClose={() => setOpen(false)} anchor={button} align="end" label={label}>
        {options.map((option) => (
          <MenuItem key={option.value} checked={option.value === value} onPick={() => (setOpen(false), onChange(option.value))}>
            {option.label}
          </MenuItem>
        ))}
      </Menu>
    </>
  );
}

/** The open dialogs, the one on top last: only that one hears keys. */
const dialogs: symbol[] = [];

interface Asks {
  onClose: () => void;
  title: string;
  /** Only its own buttons and Escape answer it. */
  question?: boolean;
  children: ReactNode;
}

function Asked({ onClose, title, question = false, children }: Asks) {
  const shade = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const id = useId();
  const leaving = useLeaving(shade);
  const close = useRef(onClose);
  close.current = onClose;

  useEffect(() => {
    if (leaving) return;
    const me = Symbol();
    dialogs.push(me);
    const before = document.activeElement as HTMLElement | null;
    const reachable = () => [...(panel.current?.querySelectorAll<HTMLElement>("button:not(:disabled), input, a[href], [tabindex='0']") ?? [])];
    // The first thing in it, or the dialog itself when that is only the way out.
    (panel.current?.querySelector<HTMLElement>("[data-autofocus]") ?? panel.current)?.focus();
    const keep = (event: KeyboardEvent) => {
      if (dialogs.at(-1) !== me) return;
      if (event.key === "Escape" && !event.defaultPrevented) {
        event.preventDefault();
        close.current();
      }
      if (event.key !== "Tab") return;
      const all = reachable();
      const [first, last] = [all[0], all.at(-1)];
      const inside = panel.current?.contains(document.activeElement);
      if (event.shiftKey ? document.activeElement === first || !inside || document.activeElement === panel.current : document.activeElement === last || !inside) {
        event.preventDefault();
        (event.shiftKey ? last : first)?.focus();
      }
    };
    window.addEventListener("keydown", keep);
    return () => {
      window.removeEventListener("keydown", keep);
      dialogs.splice(dialogs.indexOf(me), 1);
      before?.focus();
    };
  }, [leaving]);

  return (
    <div ref={shade} className="shade" data-leaving={leaving} onPointerDown={(event) => event.target === event.currentTarget && !question && onClose()}>
      <div ref={panel} className="popover dialog" role={question ? "alertdialog" : "dialog"} aria-modal="true" aria-labelledby={id} tabIndex={-1}>
        <h2 id={id}>{title}</h2>
        {!question && (
          <span className="dialog-close">
            <IconButton icon={X} label="Close" onClick={onClose} />
          </span>
        )}
        {children}
      </div>
    </div>
  );
}

/** Asks or shows one thing, with everything else out of reach until it is answered. */
export function Dialog({ open, ...asks }: Asks & { open: boolean }) {
  return createPortal(<AnimatePresence>{open && <Asked key="asked" {...asks} />}</AnimatePresence>, document.body);
}
