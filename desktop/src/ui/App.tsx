import { useEffect, useState } from "react";

import { call, usePeers } from "../core/link";
import { AiQuestion } from "../features/ai/Question";
import { ScreensQuestion, ScreensWatched } from "../features/screens";
import { Linking } from "./Linking";
import { ContextMenu } from "./Menu";
import { Shell } from "./Shell";

export function App() {
  const peers = usePeers();
  // The first phone's arrival is part of linking it, so that screen stays until it is left.
  const [linking, setLinking] = useState(false);
  const none = peers?.length === 0;
  useEffect(() => {
    if (none) setLinking(true);
  }, [none]);
  // Whoever looks at the window wants the phones now, not at the next try.
  useEffect(() => {
    const hurry = () => void call("link", "hurry").catch(() => {});
    window.addEventListener("focus", hurry);
    return () => window.removeEventListener("focus", hurry);
  }, []);
  if (peers === null) return null;
  // The questions show whatever the window shows, a phone linked or not. The last one lies on top.
  return (
    <div className="window">
      <ScreensWatched />
      {none || linking ? (
        <main className="first">
          <Linking onDone={() => setLinking(false)} />
        </main>
      ) : (
        <Shell />
      )}
      <AiQuestion />
      <ScreensQuestion />
      <ContextMenu />
    </div>
  );
}
