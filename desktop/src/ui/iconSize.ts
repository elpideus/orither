/** How much of its square a round icon covers on an Android launcher, and so any other icon beside it. */
const COVERS = 0.66;
/** What lets less through than this is no part of the icon, but its shadow. */
const SEEN = 40;

/**
 * How much smaller an icon is drawn so that a square one looks as large as the round ones beside it.
 * Launchers do the same: what counts is the area the icon takes, gaps in it included. `pixels` is a
 * square picture, four bytes to a pixel.
 */
export function scaleOf(pixels: Uint8ClampedArray): number {
  const side = Math.sqrt(pixels.length / 4);
  let covered = 0;
  for (let y = 0; y < side; y++) {
    let [first, last] = [-1, -1];
    for (let x = 0; x < side; x++) {
      if (pixels[(y * side + x) * 4 + 3] < SEEN) continue;
      if (first < 0) first = x;
      last = x;
    }
    if (first >= 0) covered += last - first + 1;
  }
  const area = covered / side ** 2;
  return area > COVERS ? Math.sqrt(COVERS / area) : 1;
}
