import { createContext, useContext } from "react";

export interface Nav {
  /** The page shown: "home" or a feature's id. */
  page: string;
  /** What the page is asked to show, after its id, as "phones/<id>" for a phone in Settings. */
  rest: string;
  /** Opens a page, by its id and what it should show: "calls", "settings/phones". `instead` is for another choice on the same page, which is no step to go back over. */
  go: (path: string, instead?: boolean) => void;
  /** Goes back over so many steps, or forward with a negative number. */
  back: (steps?: number) => void;
  /** What the places before this one are called, the last one first. */
  before: string[];
  /** Whether back was used, so that there is a way on. */
  forward: boolean;
}

export const NavContext = createContext<Nav>({ page: "home", rest: "", go: () => {}, back: () => {}, before: [], forward: false });

/** Which page is open, and a way to open another. */
export const useNav = () => useContext(NavContext);
