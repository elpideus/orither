import { useEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent } from "react";

import { Button } from "../../ui/kit";
import { laid, MOST, moved, START, zoomed, type Size, type View } from "./crop";

/** The side of the window over the picture. */
const WINDOW = 232;
/** How far an arrow key moves the picture, in parts of the window. */
const STEP = 0.04;
const CLOSER = 1.15;

/** A picture under a square window: dragged and enlarged until the right part shows. */
export function Cropper({ src, size, busy, onUse, onBack }: { src: string; size: Size; busy: boolean; onUse: (view: View) => void; onBack: () => void }) {
  const [view, setView] = useState(START);
  const stage = useRef<HTMLDivElement>(null);
  const from = useRef<{ x: number; y: number } | null>(null);
  const at = laid(view, size);

  // It takes the place of what had the keyboard.
  useEffect(() => stage.current!.focus(), []);

  // React listens to the wheel without a way to keep the dialog from scrolling.
  useEffect(() => {
    const element = stage.current!;
    const wheel = (event: WheelEvent) => {
      event.preventDefault();
      const box = element.getBoundingClientRect();
      const point = { x: (event.clientX - box.left - box.width / 2) / WINDOW, y: (event.clientY - box.top - box.height / 2) / WINDOW };
      setView((now) => zoomed(now, size, now.zoom * Math.exp(-event.deltaY * (event.deltaMode === 1 ? 0.05 : 0.002)), point));
    };
    element.addEventListener("wheel", wheel, { passive: false });
    return () => element.removeEventListener("wheel", wheel);
  }, [size]);

  const drag = (event: PointerEvent<HTMLDivElement>) => {
    if (!from.current) return;
    const { x, y } = from.current;
    from.current = { x: event.clientX, y: event.clientY };
    setView((now) => moved(now, size, (event.clientX - x) / WINDOW, (event.clientY - y) / WINDOW));
  };
  const keys = (event: KeyboardEvent) => {
    const by = { ArrowLeft: [STEP, 0], ArrowRight: [-STEP, 0], ArrowUp: [0, STEP], ArrowDown: [0, -STEP] }[event.key];
    const closer = event.key === "+" || event.key === "=" ? CLOSER : event.key === "-" ? 1 / CLOSER : null;
    if (by) setView((now) => moved(now, size, by[0], by[1]));
    else if (closer) setView((now) => zoomed(now, size, now.zoom * closer));
    else return;
    event.preventDefault();
  };
  return (
    <div className="cropper">
      <div
        ref={stage}
        className="cropper-stage"
        role="group"
        tabIndex={0}
        aria-label="The part of the picture to use. The arrow keys move it, plus and minus change its size."
        style={{ "--window": `${WINDOW}px` } as CSSProperties}
        onPointerDown={(event) => {
          if (event.button !== 0) return;
          event.currentTarget.setPointerCapture(event.pointerId);
          from.current = { x: event.clientX, y: event.clientY };
        }}
        onPointerMove={drag}
        onPointerUp={() => (from.current = null)}
        onPointerCancel={() => (from.current = null)}
        onKeyDown={keys}
      >
        <div className="cropper-window">
          <img src={src} alt="" draggable={false} style={{ left: at.left * WINDOW, top: at.top * WINDOW, width: at.width * WINDOW, height: at.height * WINDOW }} />
        </div>
        <span className="cropper-mask" />
      </div>
      <label className="cropper-size">
        <span>Size</span>
        <input type="range" className="slider" min={0} max={1} step={0.01} value={Math.log(view.zoom) / Math.log(MOST)} onChange={(event) => setView((now) => zoomed(now, size, MOST ** Number(event.target.value)))} aria-valuetext={`${Math.round(view.zoom * 100)}%`} />
      </label>
      <div className="dialog-actions">
        <Button onClick={onBack}>Back</Button>
        <Button kind="primary" disabled={busy} onClick={() => onUse(view)}>
          Use this
        </Button>
      </div>
    </div>
  );
}
