import { useEffect, useState } from "react";

const seen = () => document.visibilityState === "visible" && document.hasFocus();

/** Whether the window is in front of the person: shown and focused. Only then is what it shows read. */
export function useFront(): boolean {
  const [front, setFront] = useState(seen);
  useEffect(() => {
    const update = () => setFront(seen());
    window.addEventListener("focus", update);
    window.addEventListener("blur", update);
    document.addEventListener("visibilitychange", update);
    return () => {
      window.removeEventListener("focus", update);
      window.removeEventListener("blur", update);
      document.removeEventListener("visibilitychange", update);
    };
  }, []);
  return front;
}
