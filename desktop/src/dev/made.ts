// Pictures and sounds made on the spot, for the pretend phones.

import { iconOf, photoFor, shows } from "./showcase";

/** A picture of its own colours for each `seed`. */
export function picture(seed: string, width = 300, height = 300) {
  if (shows) return photoFor(seed, width, height);
  const hash = [...seed].reduce((sum, letter) => (sum * 31 + letter.charCodeAt(0)) >>> 0, 7);
  const hue = hash % 360;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}"><defs><linearGradient id="g" x2="1" y2="1"><stop stop-color="hsl(${hue} 55% 55%)"/><stop offset="1" stop-color="hsl(${(hue + 50) % 360} 55% 32%)"/></linearGradient></defs><rect width="100%" height="100%" fill="url(#g)"/><circle cx="${hash % width}" cy="${hash % height}" r="${width / 5}" fill="#fff" opacity=".18"/></svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

/** An app's icon: round as a phone makes most of them, or square to its edges, or a shape of its own. */
export function icon(seed: string) {
  const drawn = shows && iconOf(seed);
  if (drawn) return drawn;
  const hash = [...seed].reduce((sum, letter) => (sum * 31 + letter.charCodeAt(0)) >>> 0, 7);
  const [fill, light] = [`hsl(${hash % 360} 65% 45%)`, `hsl(${hash % 360} 80% 88%)`];
  const shape = [`<circle cx="96" cy="96" r="88" fill="${fill}"/>`, `<circle cx="96" cy="96" r="88" fill="#fff"/>`, `<rect width="192" height="192" fill="${fill}"/>`, `<path d="M96 8 184 168H8Z" fill="${fill}"/>`][[0, 0, 1, 2, 0, 3, 1][(hash >>> 3) % 7]];
  const sign = `<circle cx="96" cy="${shape.startsWith("<path") ? 120 : 96}" r="34" fill="none" stroke="${shape.includes("#fff") ? fill : light}" stroke-width="16"/>`;
  return `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="192" height="192">${shape}${sign}</svg>`)}`;
}

/** Silence, for a voice message to play. */
export function silence(seconds = 4) {
  const rate = 8000;
  const bytes = new Uint8Array(44 + rate * seconds).fill(128);
  const view = new DataView(bytes.buffer);
  const text = (at: number, words: string) => [...words].forEach((letter, index) => view.setUint8(at + index, letter.charCodeAt(0)));
  text(0, "RIFF");
  view.setUint32(4, 36 + rate * seconds, true);
  text(8, "WAVEfmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, rate, true);
  view.setUint32(28, rate, true);
  view.setUint16(32, 1, true);
  view.setUint16(34, 8, true);
  text(36, "data");
  view.setUint32(40, rate * seconds, true);
  let binary = "";
  bytes.forEach((byte) => (binary += String.fromCharCode(byte)));
  return `data:audio/wav;base64,${btoa(binary)}`;
}
