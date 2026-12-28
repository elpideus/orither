import { LayoutGrid } from "lucide-react";
import { useMemo, useRef, useState } from "react";

import type { Feature } from "../../core/feature";
import { usePhone } from "../../core/link";
import { OffNotice, OffPage, useOff } from "../../ui/Access";
import { Empty, Loaded, Notice, PageHead, Search, Segmented } from "../../ui/kit";
import { index, query, rank } from "../search/rank";
import { filling, Skeleton } from "../../ui/Skeleton";
import { AppTile, TileBones } from "./AppTile";
import { launch, useApps, useIntegrated, useMostUsed } from "./shared";
import { names } from "../files/sort";
import "./apps.css";

/** The window full of them, in columns of 96 and rows of 104. */
const appBones = () => (
  <Skeleton className="page-body" open="down">
    <div className="apps-grid">
      <TileBones count={Math.ceil(window.innerWidth / 96) * filling(104)} />
    </div>
  </Skeleton>
);

/** Moves between tiles as they lie on the page, up and down included. */
function moveInGrid(event: React.KeyboardEvent<HTMLElement>) {
  const tiles = [...event.currentTarget.querySelectorAll<HTMLElement>(".app-tile")];
  const at = tiles.indexOf(document.activeElement as HTMLElement);
  if (at < 0) return;
  const top = tiles[0].offsetTop;
  const across = Math.max(1, tiles.findIndex((tile) => tile.offsetTop > top));
  const step = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: across, ArrowUp: -across }[event.key];
  if (!step) return;
  event.preventDefault();
  tiles[Math.min(Math.max(at + step, 0), tiles.length - 1)].focus();
}

function Page() {
  const phone = usePhone();
  const apps = useApps();
  const off = useOff("apps");
  const windows = useOff("app-windows");
  const [integrated, setIntegrated] = useIntegrated();
  const [order, setOrder] = useState<"name" | "used">("name");
  const [search, setSearch] = useState("");
  const most = useMostUsed(apps.data);
  const page = useRef<HTMLDivElement>(null);
  const indexed = useMemo(() => {
    const sorted = order === "used" ? most : [...(apps.data ?? [])].sort((a, b) => names.compare(a.label, b.label));
    return sorted.map((app, at) => ({ item: app, indexed: index({ title: app.label }), worth: -at }));
  }, [apps.data, most, order]);
  const shown = useMemo(() => (search.trim() ? rank(query(search), indexed, 400) : indexed).map(({ item }) => item), [indexed, search]);

  if (off && !apps.data) {
    return (
      <div className="page">
        <PageHead title="Apps" />
        <OffPage access={off} />
      </div>
    );
  }
  return (
    <div className="page" ref={page}>
      <PageHead title="Apps">
        <div className="apps-search" onKeyDown={(event) => event.key === "Enter" && shown[0] && void launch(shown[0], integrated)}>
          <Search value={search} onChange={setSearch} placeholder="Search" autoFocus />
        </div>
        <Segmented
          label="Order"
          value={order}
          options={[
            { value: "name", label: "A to Z" },
            { value: "used", label: "Most used" },
          ]}
          onChange={setOrder}
        />
        <Segmented
          label="Open apps"
          value={integrated ? "here" : "phone"}
          options={[
            { value: "here", label: "In windows here" },
            { value: "phone", label: "On the phone" },
          ]}
          onChange={(where) => setIntegrated(where === "here")}
        />
      </PageHead>
      {windows && integrated && <OffNotice access={windows} />}
      {apps.away && apps.data && <Notice>{phone?.device.name} is not connected. Its apps open again as soon as it is back.</Notice>}
      <Loaded remote={apps} skeleton={appBones()}>
        {() =>
          shown.length ? (
            <div className="page-body">
              <div className="apps-grid fills" data-away={apps.away} onKeyDown={moveInGrid}>
                {shown.map((app) => (
                  <AppTile key={app.package} app={app} />
                ))}
              </div>
            </div>
          ) : (
            <Empty title={search.trim() ? `No app called “${search.trim()}”` : "No apps on this phone"} />
          )
        }
      </Loaded>
    </div>
  );
}

export const apps: Feature = { id: "apps", title: "Apps", icon: LayoutGrid, Page, tab: true };
