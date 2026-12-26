import { type ReactNode, useEffect, useRef } from "react";

import { useNav } from "../../core/nav";
import { Option } from "../../ui/kit";
import { settings, type SettingId } from "./registry";

/** A setting by its name in the registry, which a search can lead to: it scrolls into view and stands out. */
export function Setting({ id, title, detail, children }: { id: SettingId; title?: string; detail?: ReactNode; children?: ReactNode }) {
  const { page, rest } = useNav();
  const row = useRef<HTMLDivElement>(null);
  const found = page === "settings" && rest === `${settings[id].category}/${id}`;
  useEffect(() => {
    if (found) row.current?.scrollIntoView({ block: "center" });
  }, [found]);
  return (
    <Option ref={row} data-found={found} title={title ?? settings[id].title} detail={detail}>
      {children}
    </Option>
  );
}
