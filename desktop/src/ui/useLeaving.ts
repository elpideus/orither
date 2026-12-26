import { usePresence } from "motion/react";
import { useLayoutEffect, type RefObject } from "react";

/** Longer than anything takes to leave, for a window that is not drawn meanwhile. */
const AT_MOST = 400;

/**
 * Lets something leave the way its CSS says. Inside `AnimatePresence`, it is true from the moment the
 * element is to go: put it on the element as `data-leaving`, and it stays until what that sets off is over.
 */
export function useLeaving(element: RefObject<Element | null>): true | undefined {
  const [here, gone] = usePresence();
  useLayoutEffect(() => {
    if (here) return;
    const moves = element.current?.getAnimations() ?? [];
    const late = setTimeout(gone, AT_MOST);
    void Promise.allSettled(moves.map(({ finished }) => finished)).then(gone);
    return () => clearTimeout(late);
  }, [here, gone, element]);
  return here ? undefined : true;
}
