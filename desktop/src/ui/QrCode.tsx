import { useMemo } from "react";

import { qrModules } from "./qr";
import "./QrCode.css";

/** The dots of a QR code, with its three corner squares drawn as one shape each. */
export function QrCode({ text, label }: { text: string; label: string }) {
  const { size, data } = useMemo(() => qrModules(text), [text]);
  const inCorner = (x: number, y: number) => ((x < 7 || x >= size - 7) && y < 7) || (x < 7 && y >= size - 7);
  const corners = [
    [0, 0],
    [size - 7, 0],
    [0, size - 7],
  ];
  return (
    <svg className="qr" viewBox={`-3 -3 ${size + 6} ${size + 6}`} role="img" aria-label={label}>
      <rect x="-3" y="-3" width={size + 6} height={size + 6} rx="3" fill="#fff" />
      {data.flatMap((row, y) =>
        row.map((dark, x) => dark && !inCorner(x, y) && <rect key={`${x},${y}`} x={x + 0.08} y={y + 0.08} width="0.84" height="0.84" rx="0.3" />),
      )}
      {corners.map(([x, y]) => (
        <g key={`${x},${y}`}>
          <rect x={x + 0.5} y={y + 0.5} width="6" height="6" rx="1.6" fill="none" stroke="#111" />
          <rect x={x + 2} y={y + 2} width="3" height="3" rx="0.8" />
        </g>
      ))}
    </svg>
  );
}
