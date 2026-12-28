import { type ReactNode, useLayoutEffect, useMemo, useRef, useState } from "react";

import { Skeleton, times, Words } from "../../ui/Skeleton";
import { boxStyle } from "./Collection";
import { laidOut, type Shape } from "./layout";

/** More than any window has room for. Only those in view are there. */
const MANY = 5000;

/** A list before it is known what is in it: as many places as there is room for, each where one of the list will be. */
export function CollectionBones({ shape, children }: { shape: Shape; /** What one looks like. */ children: (at: number) => ReactNode }) {
  const inner = useRef<HTMLDivElement>(null);
  const [{ width, height }, setRoom] = useState({ width: 0, height: 0 });
  useLayoutEffect(() => {
    const element = inner.current!;
    const measure = () => setRoom({ width: element.clientWidth, height: element.clientHeight });
    measure();
    const watcher = new ResizeObserver(measure);
    watcher.observe(element);
    return () => watcher.disconnect();
  }, []);
  const layout = useMemo(() => laidOut([MANY], width, shape), [width, shape]);
  const [, count] = width > 0 ? layout.between(0, height) : [0, 0];
  return (
    <Skeleton className="collection" open="down">
      <div ref={inner} className="collection-inner">
        {shape.heading > 0 && (
          <h2>
            <Words wide="8rem" />
          </h2>
        )}
        {times(count, (at) => (
          <div key={at} className="slot" style={boxStyle(layout.box(at))}>
            {children(at)}
          </div>
        ))}
      </div>
    </Skeleton>
  );
}
