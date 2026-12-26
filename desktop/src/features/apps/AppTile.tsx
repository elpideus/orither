import { AppWindow, Smartphone } from "lucide-react";

import { menuOf } from "../../ui/Menu";
import { Icon, launch, useIntegrated, type App } from "./shared";

/** An app as its icon and name. A click opens it where apps open; a right click, or Alt+Enter, offers the other place too. */
export function AppTile({ app }: { app: App }) {
  const [integrated] = useIntegrated();
  return (
    <button
      type="button"
      className="app-tile"
      title={app.label}
      onClick={(event) => void launch(app, event.altKey ? !integrated : integrated)}
      {...menuOf(app.label, () => [
        { icon: AppWindow, label: "Open in a window here", run: () => void launch(app, true) },
        { icon: Smartphone, label: "Open on the phone", run: () => void launch(app, false) },
      ])}
    >
      <Icon app={app} size={48} />
      <span>{app.label}</span>
    </button>
  );
}
