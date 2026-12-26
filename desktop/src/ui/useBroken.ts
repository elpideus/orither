import { useEffect, useState } from "react";

import { usePhone } from "../core/link";

/** Whether a picture from the phone did not come, and what to call then. Once the phone is back it is asked for again. */
export function useBroken(): [boolean, () => void] {
  const online = usePhone()?.online;
  const [broken, setBroken] = useState(false);
  useEffect(() => {
    if (online) setBroken(false);
  }, [online]);
  return [broken, () => setBroken(true)];
}
