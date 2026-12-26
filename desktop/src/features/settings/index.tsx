import { Settings as Gear } from "lucide-react";
import { type ComponentType, useMemo, useState } from "react";

import type { Feature } from "../../core/feature";
import { useNav } from "../../core/nav";
import { Back } from "../../ui/Back";
import { Glider } from "../../ui/Glider";
import { Search } from "../../ui/kit";
import { moveFocus } from "../../ui/Menu";
import { AiSettings } from "../ai/Settings";
import { index, query, rank } from "../search/rank";
import { UpdateSettings } from "../updates";
import { WhatsAppSettings } from "../whatsapp/Settings";
import { About, AppsAndScreen, Calls, General, KeyboardAndTrackpad, Notifications, SoundAndCamera } from "./parts";
import { PhoneSettings } from "./Phones";
import { categories, categoryOf, settingIds, settingPath, settings as named } from "./registry";
import "./settings.css";

const PARTS: Record<string, ComponentType> = {
  general: General,
  notifications: Notifications,
  apps: AppsAndScreen,
  sound: SoundAndCamera,
  input: KeyboardAndTrackpad,
  calls: Calls,
  whatsapp: WhatsAppSettings,
  ai: AiSettings,
  updates: UpdateSettings,
  about: About,
};

const FINDABLE = [
  ...settingIds.map((id) => ({ item: { title: named[id].title, under: categoryOf(id).title, path: settingPath(id) }, indexed: index(named[id]), worth: 1 })),
  ...categories.map(({ id, title, also }) => ({ item: { title, under: "", path: `settings/${id}` }, indexed: index({ title, also }), worth: 0 })),
];

function Page() {
  const { rest, go } = useNav();
  const [search, setSearch] = useState("");
  const [chosen = "", inside = ""] = rest.split("/");
  const category = categories.find(({ id }) => id === chosen) ?? categories[0];
  const found = useMemo(() => rank(query(search), FINDABLE, 12).map(({ item }) => item), [search]);
  const Part = PARTS[category.id];
  const open = (path: string) => {
    setSearch("");
    go(path);
  };
  return (
    <div className="settings">
      <div className="settings-side island">
        <header>
          <Back />
          <h1>Settings</h1>
        </header>
        <div onKeyDown={(event) => event.key === "Enter" && found[0] && open(found[0].path)}>
          <Search value={search} onChange={setSearch} placeholder="Search settings" />
        </div>
        <nav aria-label="Settings" onKeyDown={(event) => moveFocus(event, { next: ["ArrowDown"], back: ["ArrowUp"] })}>
          {!search.trim() && <Glider on={category.id} />}
          {search.trim()
            ? found.map(({ title, under, path }) => (
                <button key={path} type="button" className="side-item nav-item settings-found" onClick={() => open(path)}>
                  <span className="nav-label">
                    {title}
                    {under && <small>{under}</small>}
                  </span>
                </button>
              ))
            : categories.map(({ id, title, icon: Icon }) => (
                <button key={id} type="button" className="side-item nav-item" aria-current={category.id === id ? "page" : undefined} onClick={() => go(`settings/${id}`)}>
                  <span className="nav-icon">
                    <Icon size={17} />
                  </span>
                  <span className="nav-label">{title}</span>
                </button>
              ))}
          {search.trim() && found.length === 0 && <p className="dim settings-none">No setting for “{search.trim()}”.</p>}
        </nav>
      </div>
      <div className="settings-main shown" key={`${category.id}/${category.id === "phones" ? inside : ""}`}>
        <div className="settings-page">
          {category.id !== "about" && !(category.id === "phones" && inside && inside !== "link-phone") && <h2 className="settings-title">{category.title}</h2>}
          {Part ? <Part /> : <PhoneSettings id={inside} />}
        </div>
      </div>
    </div>
  );
}

export const settings: Feature = { id: "settings", title: "Settings", icon: Gear, Page };
