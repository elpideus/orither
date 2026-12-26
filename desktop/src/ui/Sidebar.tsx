import { BatteryCharging, BatteryFull, BatteryLow, BatteryMedium, ChevronsUpDown, House, PanelLeftClose, PanelLeftOpen, Plus, Search, Settings, SlidersHorizontal, type LucideIcon } from "lucide-react";
import { useRef, useState, useSyncExternalStore, type RefObject } from "react";

import type { Feature } from "../core/feature";
import { routeWords, select, useCall, useNotice, usePeers, usePhone, type PeerStatus } from "../core/link";
import { useNav } from "../core/nav";
import { useSetting } from "../core/settings";
import { features } from "../features";
import { openSearch } from "../features/search/panel";
import { useRingingPhones } from "../features/calls/state";
import { DevicePicture } from "../features/devices/DevicePicture";
import { Changes } from "./Changes";
import { Keys } from "./kit";
import { Menu, menuOf, MenuItem, moveFocus } from "./Menu";
import { phoneEntries } from "./phoneEntries";
import { useSidebarShape } from "./SidebarShape";
import { Tips } from "./Tips";

/** Every page in the sidebar, in order. Asked for when needed, since search, which lists them, is a feature itself. */
export const pages = (): Feature[] => [{ id: "home", title: "Home", icon: House }, ...features.filter((feature) => feature.Page && feature.tab)];

interface Battery {
  level: number;
  charging: boolean;
}

function batteryIcon({ level, charging }: Battery): LucideIcon {
  if (charging) return BatteryCharging;
  if (level > 70) return BatteryFull;
  return level > 25 ? BatteryMedium : BatteryLow;
}

function BatteryLevel() {
  const battery = useCall<Battery>("system", "battery");
  useNotice("system", "battery", battery.reload);
  if (!battery.data) return null;
  const Icon = batteryIcon(battery.data);
  return (
    <span className="phone-battery num" data-low={battery.data.level <= 15 && !battery.data.charging} aria-label={`Battery ${battery.data.level}%`}>
      <Icon size={14} />
      <span>
        <Changes to={battery.data.level} />%
      </span>
    </span>
  );
}

function Picture({ phone }: { phone: PeerStatus }) {
  const ringing = useRingingPhones().includes(phone.id);
  return <DevicePicture phone={phone} size={28} dot ringing={ringing} />;
}

/** The phone in focus: its name, how it is reached, its battery, and the others a click away. */
function PhoneSwitcher() {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const phones = usePeers() ?? [];
  const phone = usePhone();
  const { go } = useNav();
  if (!phone) return null;
  const pick = (then: () => void) => () => {
    setOpen(false);
    then();
  };
  return (
    <>
      <button
        ref={button}
        type="button"
        className="side-item phone-button"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={`${phone.device.name}, ${routeWords(phone)}. Phones`}
        data-tip={`${phone.device.name}, ${routeWords(phone)}`}
        onClick={() => setOpen(!open)}
        {...menuOf(phone.device.name, () => phoneEntries(phone, go))}
      >
        <Picture phone={phone} />
        <span className="phone-words">
          <strong title={phone.device.name}>{phone.device.name}</strong>
          <span className="phone-facts">
            <span>
              <Changes key={phone.id} to={routeWords(phone)} />
            </span>
            {phone.online && <BatteryLevel key={phone.id} />}
          </span>
        </span>
        <ChevronsUpDown size={14} className="dim" />
      </button>
      <Menu open={open} onClose={() => setOpen(false)} anchor={button} label="Phones">
        {phones.map((other) => (
          <button key={other.id} type="button" className="menu-item phone-item" role="menuitemradio" aria-checked={other.id === phone.id} onClick={pick(() => void select(other.id))}>
            <Picture phone={other} />
            <span>
              {other.device.name}
              <small>{routeWords(other)}</small>
            </span>
          </button>
        ))}
        <hr />
        <MenuItem icon={SlidersHorizontal} onPick={pick(() => go(`settings/phones/${phone.id}`))}>
          {`${phone.device.name} settings`}
        </MenuItem>
        <MenuItem icon={Plus} onPick={pick(() => go("link"))}>
          Link a phone
        </MenuItem>
      </Menu>
    </>
  );
}

/** How many things wait: a number beside a name, and a dot on the icon where there is no name. */
function Count({ feature }: { feature: Required<Pick<Feature, "useCount">> }) {
  const count = feature.useCount();
  if (count === 0) return null;
  return (
    <span className="nav-count num">
      <Changes to={count > 99 ? "99+" : count} />
      <span className="unseen"> unread</span>
    </span>
  );
}

function Item({ feature, keys }: { feature: Feature; keys?: string }) {
  const { page, go } = useNav();
  const { id, title, icon: Icon, useCount } = feature;
  return (
    <button type="button" className="side-item nav-item" data-page={id} data-tip={title} data-keys={keys} aria-current={page === id ? "page" : undefined} onClick={() => go(id)}>
      <span className="nav-icon">
        <Icon size={17} />
      </span>
      <span className="nav-label">{title}</span>
      {useCount && <Count feature={{ useCount }} />}
    </button>
  );
}

const narrow = matchMedia("(width < 960px)");

function useNarrow(): boolean {
  return useSyncExternalStore(
    (notify) => {
      narrow.addEventListener("change", notify);
      return () => narrow.removeEventListener("change", notify);
    },
    () => narrow.matches,
  );
}

const SETTINGS = { id: "settings", title: "Settings", icon: Settings };

/** Where everything is: the phone, the search, the pages, and Settings at the bottom. `stage` is what is beside it. */
export function Sidebar({ stage }: { stage: RefObject<HTMLElement | null> }) {
  const [collapsed, setCollapsed] = useSetting("sidebar.collapsed", false);
  const small = useNarrow();
  const rail = collapsed || small;
  const { page } = useNav();
  const aside = useRef<HTMLElement>(null);
  const inside = useRef<HTMLDivElement>(null);
  const { under, over } = useSidebarShape({ aside, inside, stage }, rail, page, [...pages(), SETTINGS]);
  const names = rail ? "Show names" : "Show icons only";
  return (
    <aside ref={aside} className="sidebar" data-rail={rail}>
      {under}
      <div ref={inside} className="sidebar-in">
        <PhoneSwitcher />
        {/* Home has the large search itself, and this one leads into it. It stays, so that nothing moves from page to page. */}
        <button type="button" className="side-item nav-search" data-quiet={page === "home"} data-tip="Search" data-keys="Ctrl K" onClick={openSearch}>
          <span className="nav-icon">
            <Search size={16} />
          </span>
          <span className="nav-label">Search</span>
          <Keys>Ctrl K</Keys>
        </button>
        <nav className="nav" aria-label="Pages" onKeyDown={(event) => moveFocus(event, { next: ["ArrowDown"], back: ["ArrowUp"] })}>
          {pages().map((feature, index) => (
            <Item key={feature.id} feature={feature} keys={index < 9 ? `Ctrl ${index + 1}` : undefined} />
          ))}
        </nav>
        <div className="sidebar-foot">
          <Item feature={SETTINGS} keys="Ctrl ," />
          {!small && (
            <button type="button" className="side-item nav-item nav-fold" aria-label={names} data-tip={names} onClick={() => setCollapsed(!collapsed)}>
              <span className="nav-icon">{rail ? <PanelLeftOpen size={17} /> : <PanelLeftClose size={17} />}</span>
              <span className="nav-label">Collapse</span>
            </button>
          )}
        </div>
      </div>
      {over}
      {rail && <Tips inside={inside} />}
    </aside>
  );
}
