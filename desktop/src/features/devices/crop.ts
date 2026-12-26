// A picture under a square window, moved and enlarged until the right part shows. Pure, so that tests can try any picture.

export interface Size {
  width: number;
  height: number;
}

/** What is in the middle of the window, in parts of the picture's width and height, and how much larger the picture is than what just fills it. */
export interface View {
  x: number;
  y: number;
  zoom: number;
}

export const MOST = 6;
export const START: View = { x: 0.5, y: 0.5, zoom: 1 };

const between = (least: number, value: number, most: number) => Math.min(Math.max(value, least), most);

/** Half the window, in parts of the picture's width and height. */
function half({ width, height }: Size, zoom: number) {
  const side = Math.min(width, height) / zoom;
  return { x: side / 2 / width, y: side / 2 / height };
}

/** The view closest to `view` that leaves none of the window empty. */
export function held(view: View, picture: Size): View {
  const zoom = between(1, view.zoom, MOST);
  const { x, y } = half(picture, zoom);
  return { zoom, x: between(x, view.x, 1 - x), y: between(y, view.y, 1 - y) };
}

/** After the picture was moved by so much of the window's side. */
export function moved(view: View, picture: Size, right: number, down: number): View {
  const { x, y } = half(picture, view.zoom);
  return held({ ...view, x: view.x - right * 2 * x, y: view.y - down * 2 * y }, picture);
}

/** Enlarged to `zoom` around a point of the window, told from its middle in parts of its side. That point stays where it is. */
export function zoomed(view: View, picture: Size, zoom: number, at = { x: 0, y: 0 }): View {
  const to = between(1, zoom, MOST);
  const [before, after] = [half(picture, view.zoom), half(picture, to)];
  return held({ zoom: to, x: view.x + at.x * 2 * (before.x - after.x), y: view.y + at.y * 2 * (before.y - after.y) }, picture);
}

/** What the computer cuts out: where it begins, in parts of the width and height, and its side, in parts of the shorter one. */
export function squareOf(view: View, picture: Size): { x: number; y: number; side: number } {
  const { x, y } = half(picture, view.zoom);
  return { x: view.x - x, y: view.y - y, side: 1 / view.zoom };
}

/** Where the picture lies under a window of one, for drawing it. */
export function laid(view: View, picture: Size): { left: number; top: number; width: number; height: number } {
  const short = Math.min(picture.width, picture.height);
  const [width, height] = [(picture.width / short) * view.zoom, (picture.height / short) * view.zoom];
  return { left: 0.5 - view.x * width, top: 0.5 - view.y * height, width, height };
}
