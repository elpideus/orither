import { Search } from "lucide-react";
import { useEffect } from "react";
import { createPortal } from "react-dom";

import type { Feature } from "../../core/feature";
import { useStore } from "../../core/store";
import { openSearch, panel } from "./panel";
import { SearchBox } from "./SearchBox";

const close = () => panel.set(false);

/** The search over any page. It is there at once and gone at once: nothing to wait for between a thought and an app. */
function Ambient() {
  const open = useStore(panel);
  useEffect(() => {
    const keys = (event: KeyboardEvent) => {
      if (!event.ctrlKey || event.altKey || event.shiftKey || event.key.toLowerCase() !== "k") return;
      event.preventDefault();
      if (panel.get()) close();
      else if (!document.querySelector(".shade")) openSearch();
    };
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, []);
  if (!open) return null;
  return createPortal(
    <div className="find-shade" onPointerDown={(event) => event.target === event.currentTarget && close()}>
      <div className="popover find-panel" role="dialog" aria-modal="true" aria-label="Search" onBlur={({ currentTarget, relatedTarget }) => !currentTarget.contains(relatedTarget) && !relatedTarget?.closest(".menu") && document.hasFocus() && close()}>
        <SearchBox placeholder="Apps, people, chats and settings" suggest autoFocus onDone={close} onLeave={close} />
      </div>
    </div>,
    document.body,
  );
}

export const search: Feature = { id: "search", title: "Search", icon: Search, Ambient };
