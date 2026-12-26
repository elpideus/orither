import { LayoutGrid } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

import { isTurnedOff } from "../../core/access";
import { usePhone } from "../../core/link";
import { useNav } from "../../core/nav";
import { OffNotice, useOff } from "../../ui/Access";
import { Button, useSlow } from "../../ui/kit";
import { AppTile } from "./AppTile";
import { useApps, useIntegrated, useMostUsed } from "./shared";
import "./apps.css";

const TILE = 96;
/** Below this height a second row of apps would push the news off the screen. */
const LOW = 640;

/** How many apps fit in so many rows. */
function useRoom(rows: number) {
  const grid = useRef<HTMLDivElement>(null);
  const [room, setRoom] = useState(0);
  useLayoutEffect(() => {
    const measure = () => setRoom(Math.max(1, Math.floor((grid.current?.clientWidth ?? 0) / TILE)) * (window.innerHeight < LOW ? 1 : rows));
    const observer = new ResizeObserver(measure);
    observer.observe(grid.current!);
    measure();
    window.addEventListener("resize", measure);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, [rows]);
  return { grid, room };
}

/** Home's apps: the ones used most, each a click away. */
export function AppGrid({ rows }: { rows: number }) {
  const { go } = useNav();
  const phone = usePhone();
  const apps = useApps();
  const most = useMostUsed(apps.data);
  // Apps that open in windows here need nothing of the phone's own screen.
  const [integrated] = useIntegrated();
  const windows = useOff("app-windows");
  const onPhone = useOff("apps");
  const off = !integrated || windows ? onPhone : undefined;
  const { grid, room } = useRoom(rows);
  const slow = useSlow(apps.data === undefined && !apps.away && !apps.error);
  const shown = most.slice(0, room - 1);
  return (
    <nav aria-label="Apps">
      {off && (isTurnedOff(off) ? <p className="home-none">Opening apps is turned off on the phone.</p> : <OffNotice access={off} />)}
      <div className="apps-grid fills" ref={grid} data-away={apps.away}>
        {shown.map((app) => (
          <AppTile key={app.package} app={app} />
        ))}
        {slow && Array.from({ length: Math.max(0, room - 1) }, (_, index) => <span key={index} className="app-ghost" />)}
        {shown.length > 0 && (
          <button type="button" className="app-tile" onClick={() => go("apps")}>
            <span className="app-all">
              <LayoutGrid size={20} />
            </span>
            <span>All apps</span>
          </button>
        )}
      </div>
      {apps.data === undefined && apps.away && !off && <p className="home-none">The apps on {phone?.device.name} show here once it connects.</p>}
      {apps.data === undefined && apps.error && !off && (
        <p className="home-none">
          The app list did not load. {apps.error}
          <Button onClick={apps.reload}>Try again</Button>
        </p>
      )}
    </nav>
  );
}
