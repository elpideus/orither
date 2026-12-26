import { useId, useSyncExternalStore } from "react";

import { media, type PeerStatus } from "../../core/link";
import { lookOf, type Look } from "./look";
import { markDrawing } from "./Mark";
import { shapeOf } from "./shape";
import "./devices.css";

/** From here on the screen has something on it. */
const LARGE = 44;

const density = {
  subscribe: (notify: () => void) => {
    const query = matchMedia(`(resolution: ${devicePixelRatio}dppx)`);
    query.addEventListener("change", notify);
    return () => query.removeEventListener("change", notify);
  },
  now: () => devicePixelRatio,
};

interface Drawn {
  look: Look;
  size: number;
  /** Its screen is lit while it is connected. */
  on?: boolean;
  /** Says that by a dot too, where the drawing is small. */
  dot?: boolean;
  ringing?: boolean;
  /** As wide as the phone is, instead of a square around it. */
  snug?: boolean;
}

/** A phone as it looks: drawn from its own measures, or the picture the person chose for it. */
export function LookPicture({ look, size, on = true, dot = false, ringing = false, snug = false }: Drawn) {
  const clip = useId();
  const dense = useSyncExternalStore(density.subscribe, density.now);
  const { body, screen, cut, fold, keys } = shapeOf(look.screen, look.form, size, dense);
  const own = look.picture !== null;
  const mark = size >= LARGE && !own ? markDrawing(look, screen.width * (look.form === "phone" || look.form === "flip" ? 0.44 : 0.24), screen.width * 0.66) : null;
  const hair = 1 / dense;
  const radius = own ? size * 0.2 : body.r;
  const edge = own ? { x: 0, y: 0, width: size, height: size } : body;
  const at = { x: edge.x + edge.width - size * 0.02 - 1, y: edge.y + edge.height - 2.5 };
  const box = snug ? edge : { x: 0, y: 0, width: size, height: size };
  return (
    <svg className="device" width={box.width} height={box.height} viewBox={`${box.x} ${box.y} ${box.width} ${box.height}`} data-on={on} data-colour={look.colour ?? undefined} aria-hidden="true">
      {ringing && <rect className="device-rings" x={edge.x} y={edge.y} width={edge.width} height={edge.height} rx={radius} />}
      <clipPath id={clip}>
        {own ? <rect width={size} height={size} rx={radius} /> : <rect x={screen.x} y={screen.y} width={screen.width} height={screen.height} rx={screen.r} />}
      </clipPath>
      {own ? (
        <image className="device-own" href={media.url("devices", "picture", { picture: look.picture }, "")} width={size} height={size} preserveAspectRatio="xMidYMid slice" clipPath={`url(#${clip})`} />
      ) : (
        <>
          {keys.map((key) => (
            <rect key={key.y} className="device-edge" x={key.x} y={key.y} width={key.width} height={key.height} rx={key.r} />
          ))}
          <rect className="device-edge" x={body.x} y={body.y} width={body.width} height={body.height} rx={body.r} />
          {size >= LARGE && <rect className="device-body" x={body.x + hair} y={body.y + hair} width={body.width - 2 * hair} height={body.height - 2 * hair} rx={body.r - hair} />}
          <rect className="device-screen" x={screen.x} y={screen.y} width={screen.width} height={screen.height} rx={screen.r} />
          <g clipPath={`url(#${clip})`}>
            {size >= LARGE && <circle className="device-hill" cx={screen.x + screen.width * 0.9} cy={screen.y + screen.height * 1.02} r={Math.min(screen.width, screen.height) * 0.86} />}
            {cut && <rect className="device-cut" x={cut.x} y={cut.kind === "drop" || cut.kind === "notch" ? cut.y - cut.r : cut.y} width={cut.width} height={cut.kind === "drop" || cut.kind === "notch" ? cut.height + cut.r : cut.height} rx={cut.r} />}
            {fold && <line className="device-fold" {...fold} strokeWidth={hair} />}
          </g>
          {mark && (
            <svg className="device-mark" x={screen.x + (screen.width - mark.width) / 2} y={screen.y + screen.height * (look.form === "flip" ? 0.27 : 0.42) - mark.height / 2} width={mark.width} height={mark.height} viewBox={mark.box}>
              <path d={mark.path} />
            </svg>
          )}
        </>
      )}
      {dot && (
        <g className="device-dot" transform={`translate(${at.x} ${at.y})`}>
          <circle r={5.5} />
          <circle r={on ? 3.5 : 2.75} />
        </g>
      )}
    </svg>
  );
}

/** A linked phone's picture, as it is known here. */
export function DevicePicture({ phone, ...drawn }: { phone: PeerStatus } & Pick<Drawn, "size" | "dot" | "ringing" | "snug">) {
  return <LookPicture look={lookOf(phone.looks)} on={phone.online} {...drawn} />;
}
