import { Smartphone, TriangleAlert } from "lucide-react";
import { useState } from "react";

import { announce, dismiss } from "../../core/island";
import { call, useNotice, usePhone } from "../../core/link";
import { AskDelete } from "../collection/AskDelete";
import type { Shown } from "../viewer/kind";

/** How long there is to find the question on the phone. */
const FOUND_WITHIN = 15_000;
const TOAST = "photos-delete";

/**
 * Deletes photos from the phone after a question here. A phone that keeps its files from Orither asks once
 * more, on its own screen. The phone says when they are gone.
 */
export function useRemoval() {
  const phone = usePhone();
  const [asked, setAsked] = useState<{ open: boolean; photos: Shown[] }>({ open: false, photos: [] });
  const { open, photos } = asked;
  const what = photos.length === 1 ? photos[0].name : `${photos.length} items`;
  const close = () => setAsked({ open: false, photos });
  // They are gone, so the question on the phone is answered.
  useNotice("gallery", "changed", () => dismiss(TOAST));

  const remove = async () => {
    close();
    try {
      const { asks } = await call<{ asks: "screen" | "notification" | null }>("gallery", "delete", { ids: photos.map(({ id }) => id) }, phone?.id);
      if (asks) announce({ id: TOAST, icon: Smartphone, title: `Agree to it on ${phone?.device.name ?? "your phone"}`, detail: asks === "screen" ? "It asks before anything is deleted." : "It asks in a notification before anything is deleted.", lasts: FOUND_WITHIN });
    } catch (error) {
      announce({ id: TOAST, icon: TriangleAlert, title: `${what} ${photos.length === 1 ? "was" : "were"} not deleted`, detail: String(error), tone: "problem", lasts: 8_000 });
    }
  };

  return {
    ask: (photos: Shown[]) => setAsked({ open: true, photos }),
    question: <AskDelete open={open} what={what} onKeep={close} onDelete={() => void remove()} />,
  };
}
