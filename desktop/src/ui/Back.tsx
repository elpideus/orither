import { ArrowLeft } from "lucide-react";

import { useNav } from "../core/nav";
import { IconButton } from "./kit";
import { menuOf } from "./Menu";

/** How many places its menu lists. */
const LISTED = 10;

/** When it was last pressed. The next page's own one takes the focus over, so that Enter goes on back. */
let pressed = -Infinity;

/**
 * The way back to where the person was, at the top of every page. It goes through pages inside a page
 * too, as one phone in Settings. Its menu has the places before. A page with a head of its own puts it first there.
 * Where there is nothing before, as on Home at first, it is there and grey, so that nothing beside it ever moves.
 */
export function Back({ off = false }: { /** The page has to be left by its own buttons. */ off?: boolean }) {
  const { back, before } = useNav();
  const none = off || before.length === 0;
  const label = none ? "Back" : `Back to ${before[0]}`;
  return (
    <IconButton
      className="icon-button back"
      icon={ArrowLeft}
      label={label}
      title={`${label} (Alt+Left)`}
      disabled={none}
      autoFocus={performance.now() - pressed < 500}
      onClick={() => {
        pressed = performance.now();
        back();
      }}
      {...(!none && menuOf("Back", () => before.slice(0, LISTED).map((label, index) => ({ label, run: () => back(index + 1) }))))}
    />
  );
}
