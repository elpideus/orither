import { type RefObject, useCallback, useRef } from "react";

/** A field to write in, and the ref that makes it one. If it comes with words in it, one goes on behind them, not in front. */
export function useWriting(): [RefObject<HTMLTextAreaElement | null>, (field: HTMLTextAreaElement | null) => void] {
  const box = useRef<HTMLTextAreaElement>(null);
  const ref = useCallback((field: HTMLTextAreaElement | null) => {
    box.current = field;
    field?.setSelectionRange(field.value.length, field.value.length);
  }, []);
  return [box, ref];
}
