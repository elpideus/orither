import { useEffect, useRef, useState } from "react";

import { focusedId, usePeers } from "../core/link";
import { scaleOf } from "./iconSize";

const TRIES = 5;

/** How large each app's icon is drawn, by where it comes from, so that it is there at once the next time. */
const scales = new Map<string, number>();
const SAMPLE = 32;
let canvas: CanvasRenderingContext2D | null | undefined;

function measure(image: HTMLImageElement): number {
  canvas ??= Object.assign(document.createElement("canvas"), { width: SAMPLE, height: SAMPLE }).getContext("2d", { willReadFrequently: true });
  if (!canvas) return 1;
  try {
    canvas.clearRect(0, 0, SAMPLE, SAMPLE);
    canvas.drawImage(image, 0, 0, SAMPLE, SAMPLE);
    return scaleOf(canvas.getImageData(0, 0, SAMPLE, SAMPLE).data);
  } catch {
    return 1;
  }
}

interface Props {
  src: string;
  /** The phone it comes from, unless it is the one the window shows. */
  peer?: string;
  className: string;
  size?: number;
  /** Somebody's picture. Anything else is an app's icon, which is drawn as large as the ones beside it look. */
  person?: boolean;
}

/**
 * A picture that comes from a phone, with its place kept while it does not come. Just after a phone
 * connects it may not have one to give yet, and a window never asks again for an image that failed.
 */
export function PhonePicture({ src, peer = focusedId() ?? undefined, className, size, person }: Props) {
  const online = (usePeers() ?? []).some((phone) => phone.id === peer && phone.online);
  const [missing, setMissing] = useState(false);
  const [scale, setScale] = useState(scales.get(src));
  const [known] = useState(scale !== undefined);
  const tried = useRef(0);

  useEffect(() => {
    if (!online) tried.current = 0;
    if (!missing || !online || tried.current >= TRIES) return;
    const again = setTimeout(() => {
      tried.current += 1;
      setMissing(false);
    }, 1000 * 2 ** tried.current);
    return () => clearTimeout(again);
  }, [missing, online]);

  if (missing) return <span className={className} data-person={person} style={{ width: size, height: size }} />;
  return (
    <img
      className={className}
      data-person={person}
      // It comes in once it is here, at its size. One that was here before is there at once.
      data-coming={known ? undefined : scale === undefined ? "yes" : "here"}
      style={{ transform: scale === undefined || scale === 1 ? undefined : `scale(${scale})` }}
      src={src}
      crossOrigin="anonymous"
      alt=""
      width={size}
      height={size}
      draggable={false}
      loading="lazy"
      onLoad={(event) => {
        const found = person ? 1 : measure(event.currentTarget);
        scales.set(src, found);
        setScale(found);
      }}
      onError={() => setMissing(true)}
    />
  );
}
