import { useEffect, useState, type RefObject } from "react";

/** How long the pointer rests before what lies on the picture steps aside. */
const RESTS = 2_500;

/** Whether nobody moved the pointer or pressed a key over something for a while, as long as that is asked for. */
export function useIdle(element: RefObject<HTMLElement | null>, asked: boolean): boolean {
  const [idle, setIdle] = useState(false);
  useEffect(() => {
    if (!asked) return setIdle(false);
    let timer: ReturnType<typeof setTimeout>;
    const awake = () => {
      setIdle(false);
      clearTimeout(timer);
      timer = setTimeout(() => {
        // A button that the keyboard is on stays in sight.
        if (!element.current?.querySelector(":focus-visible")) setIdle(true);
      }, RESTS);
    };
    awake();
    window.addEventListener("pointermove", awake);
    window.addEventListener("pointerdown", awake);
    window.addEventListener("keydown", awake);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("pointermove", awake);
      window.removeEventListener("pointerdown", awake);
      window.removeEventListener("keydown", awake);
    };
  }, [asked, element]);
  return idle;
}
