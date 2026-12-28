import { AppWindow, Smartphone } from "lucide-react";

import { menuOf } from "../../ui/Menu";
import { Bone, times, uneven, Words } from "../../ui/Skeleton";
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

/** As many apps before they are there: round, and as large as most icons look. */
export const TileBones = ({ count }: { count: number }) =>
  times(count, (at) => (
    <div key={at} className="app-tile">
      <Bone round width={44} style={{ margin: 2 }} />
      <span>
        <Words wide={uneven(at, 44, 84)} />
      </span>
    </div>
  ));
