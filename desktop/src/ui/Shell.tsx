import { ArrowLeft, ArrowRight, RotateCw } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { refresh, useNotice } from "../core/link";
import { NavContext } from "../core/nav";
import { features } from "../features";
import { CallBar } from "../features/calls/CallBar";
import { setPlaceEntries } from "./anywhere";
import { Boundary } from "./Boundary";
import { Home } from "./Home";
import { Button, Empty, PageHead } from "./kit";
import { LinkPage } from "./Linking";
import { pages, Sidebar } from "./Sidebar";
import { Toasts } from "./Toasts";
import { useTrail } from "./useTrail";
import "./Shell.css";

/** How long a page takes to come in, in ms. What it gets later comes in by itself. */
const COMES = 220;

/** Whether the place shown has been there for a moment, so that what comes now comes to a page that stands. */
function useSettled(place: string): boolean {
  const [settled, setSettled] = useState<string>();
  useEffect(() => {
    const timer = setTimeout(() => setSettled(place), COMES);
    return () => clearTimeout(timer);
  }, [place]);
  return settled === place;
}

const failedPage = (again: () => void) => (
  <div className="page">
    <PageHead title="This page stopped working" />
    <Empty title="Something went wrong here">
      <p>The other pages still work.</p>
      <Button onClick={again}>Try again</Button>
    </Empty>
  </div>
);

/** The window once a phone is linked: the sidebar, and one page beside it. */
export function Shell() {
  const stage = useRef<HTMLElement>(null);
  const { way, within, ...nav } = useTrail(stage);
  const { page, rest, go, back, before, forward } = nav;
  const settled = useSettled(`${page}/${rest}`);

  // A notification of Orither's own opens a page, as Settings for a phone whose app needs updating.
  useNotice<{ page: string }>("nav", "open", ({ page: wanted }) => go(wanted));

  useEffect(() => {
    setPlaceEntries(() => [
      { icon: ArrowLeft, label: "Back", keys: "Alt+Left", disabled: before.length === 0, run: () => back() },
      forward && { icon: ArrowRight, label: "Forward", keys: "Alt+Right", run: () => back(-1) },
      { icon: RotateCw, label: "Refresh", keys: "F5", run: refresh },
    ]);
    return () => setPlaceEntries(() => []);
  }, [before, forward, back]);

  useEffect(() => {
    const keys = (event: KeyboardEvent) => {
      const digit = Number(event.key);
      if (event.altKey && !event.ctrlKey && (event.key === "ArrowLeft" || event.key === "ArrowRight")) back(event.key === "ArrowLeft" ? 1 : -1);
      else if (event.key === "F5" || (event.ctrlKey && !event.altKey && event.key === "r")) refresh();
      else if (event.ctrlKey && !event.altKey && event.key === ",") go("settings");
      else if (event.ctrlKey && !event.altKey && digit >= 1 && digit <= pages().length) go(pages()[digit - 1].id);
      else return;
      event.preventDefault();
    };
    const buttons = (event: MouseEvent) => {
      if (event.button !== 3 && event.button !== 4) return;
      event.preventDefault();
      back(event.button === 3 ? 1 : -1);
    };
    window.addEventListener("keydown", keys);
    window.addEventListener("mouseup", buttons);
    return () => {
      window.removeEventListener("keydown", keys);
      window.removeEventListener("mouseup", buttons);
    };
  }, [go, back]);

  const Page = page === "link" ? LinkPage : (features.find(({ id }) => id === page)?.Page ?? Home);

  return (
    <NavContext.Provider value={nav}>
      <div className="shell">
        <Sidebar stage={stage} />
        <main className="stage" ref={stage} data-way={way} data-within={within} data-settled={settled}>
          <Boundary place={`${page}/${rest}`} instead={failedPage}>
            <Page key={page} />
          </Boundary>
          <div className="stage-foot">
            <Toasts />
            <CallBar />
          </div>
        </main>
        {features.map(({ id, Ambient }) => Ambient && <Ambient key={id} />)}
      </div>
    </NavContext.Provider>
  );
}
