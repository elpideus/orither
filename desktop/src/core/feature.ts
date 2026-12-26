import type { LucideIcon } from "lucide-react";
import type { ComponentType } from "react";

/**
 * One thing Orither can do. A feature is a folder in `features/` that exports
 * one of these, and listing it in `features/index.ts` is all it takes to appear.
 */
export interface Feature {
  id: string;
  title: string;
  icon: LucideIcon;
  /** A page of its own, reached from the sidebar. */
  Page?: ComponentType;
  /** Whether the sidebar lists it. Pages it does not list are reached from elsewhere. */
  tab?: boolean;
  /** How many things wait to be read, shown at the end of its row in the sidebar. */
  useCount?: () => number;
  /** Stays mounted while the window is open, for listeners and floating UI. */
  Ambient?: ComponentType;
}
