/** How far two fingers go sideways before that is meant. */
const FAR = 60;
/** A trackpad goes on by itself for a while after the fingers are gone. This long without a word, and it is over. */
const OVER = 120;

/** Two fingers sideways on a trackpad: one step for each time, however long that rolls on. */
export function swiper(step: (by: 1 | -1) => void) {
  let gone = 0;
  let last = -Infinity;
  let taken = false;
  return ({ deltaX, timeStamp }: Pick<WheelEvent, "deltaX" | "timeStamp">) => {
    if (timeStamp - last > OVER) {
      gone = 0;
      taken = false;
    }
    last = timeStamp;
    gone += deltaX;
    if (taken || Math.abs(gone) < FAR) return;
    taken = true;
    step(gone > 0 ? 1 : -1);
  };
}
