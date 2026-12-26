import { Download, ExternalLink } from "lucide-react";
import type { ReactNode } from "react";

import { Button } from "../../ui/kit";
import type { Shown } from "./kind";
import { download, openElsewhere } from "./phone";

/** Says plainly that something does not show here, and what one can do instead. `gone` is for what no longer exists. */
export function Cannot({ item, title, online, gone = false, children }: { item: Shown; title: string; online: boolean; gone?: boolean; children?: ReactNode }) {
  return (
    <div className="viewer-cannot" role="status">
      <h2>{title}</h2>
      {children && <p>{children}</p>}
      {!gone && (
        <div>
          <Button kind="primary" disabled={!online} onClick={() => openElsewhere(item)}>
            <ExternalLink size={15} />
            Open in another program
          </Button>
          <Button disabled={!online} onClick={() => download([item])}>
            <Download size={15} />
            Download
          </Button>
        </div>
      )}
    </div>
  );
}

/** What is said of a file that is gone or may not be read, in the phone's words. */
export const Lost = ({ item, why, online }: { item: Shown; why: string; online: boolean }) => (
  <Cannot item={item} title={why.replace(/\.$/, "")} online={online} gone />
);
