import { getCurrentWebview } from "@tauri-apps/api/webview";
import { ArrowDownToLine, File, Folder, GripVertical, WifiOff } from "lucide-react";
import { useEffect, useLayoutEffect, useRef } from "react";

import type { Feature } from "../../core/feature";
import { useNotice, usePhone } from "../../core/link";
import { useNav } from "../../core/nav";
import { cameFromHere, holdGhost, told } from "./carry";
import { type Ghost, type Target, useLook } from "./look";
import { hover, leave, letGo, now } from "./places";
import type { Fetched } from "./plan";
import "./drag.css";

/** Windows counts the dots of the screen, and GTK counts as the page does. */
const scale = () => (navigator.userAgent.includes("Windows") ? devicePixelRatio : 1);

/** Hears of what is dragged over the window by the desktop, from wherever it came. */
function useArriving() {
  useEffect(() => {
    let paths: string[] = [];
    const listening = getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === "leave") return leave();
      if (payload.type !== "over") paths = payload.paths;
      if (!paths.length) return;
      const carried = cameFromHere();
      const { x, y } = payload.position;
      (payload.type === "drop" ? letGo : hover)(x / scale(), y / scale(), carried ? { carried } : { paths });
    });
    return () => void listening.then((stop) => stop());
  }, []);
}

const Where = ({ box, says, not }: Target) => (
  <div className="drop" data-not={not}>
    <div className="drop-frame" style={box} />
    <p role="status">
      {not ? <WifiOff size={15} /> : <ArrowDownToLine size={15} />}
      <span>{says}</span>
    </p>
  </div>
);

function Held({ name, picture, folder, count, says, part }: Ghost) {
  const box = useRef<HTMLDivElement>(null);
  // Its words change its size, and so where it has room.
  useLayoutEffect(() => {
    holdGhost(box.current);
    return () => holdGhost(null);
  }, [says]);
  return (
    <div className="ghost" ref={box}>
      <span className="ghost-picture">
        {picture ? <img src={picture} alt="" /> : folder ? <Folder size={20} /> : <File size={20} />}
        {count > 1 && <b className="num">{count}</b>}
      </span>
      <span className="ghost-words">
        <strong>{count > 1 ? `${count} items` : name}</strong>
        {says && <span>{says}</span>}
        {part !== undefined && (
          <i>
            <i style={{ transform: `scaleX(${part})` }} />
          </i>
        )}
      </span>
    </div>
  );
}

/** What is dragged, and where it would go. */
function Ambient() {
  const phone = usePhone();
  const { page } = useNav();
  const { ghost, target } = useLook();
  Object.assign(now, { online: phone?.online ?? false, phone: phone?.device.name ?? "Your phone", aside: page === "whatsapp" || !phone });
  useArriving();
  useNotice<Fetched>("drag", "progress", told);
  return (
    <>
      {target && <Where {...target} />}
      {ghost && <Held {...ghost} />}
    </>
  );
}

export const drag: Feature = { id: "drag", title: "Drag and drop", icon: GripVertical, Ambient };
