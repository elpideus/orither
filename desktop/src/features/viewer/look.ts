/** How a picture is looked at: how large, from where, and turned by how many quarters. */
export interface Look {
  /** 1 is all of it in the window. */
  scale: number;
  /** How far its middle is from the window's, in the window's dots. */
  x: number;
  y: number;
  /** Quarters clockwise, never taken back to zero, so that it always turns the short way. */
  turns: number;
}

export interface Size {
  width: number;
  height: number;
}

export const WHOLE: Look = { scale: 1, x: 0, y: 0, turns: 0 };

const upright = (size: Size, turns: number): Size => (turns % 2 === 0 ? size : { width: size.height, height: size.width });

/** As large as the room lets it be, and no larger than it is: a small picture is not blown up. */
export function fitted(picture: Size, room: Size, turns = 0): Size {
  const lying = upright(picture, turns);
  const scale = Math.min(1, room.width / lying.width, room.height / lying.height);
  return { width: picture.width * scale, height: picture.height * scale };
}

/** How far one can go in: until its dots are eight of the window's, or to four times for one shown as it is. */
export const closest = (picture: Size, fit: Size) => Math.max(4, (8 * picture.width) / fit.width);

/** The same look with no more empty room beside the picture than there has to be. */
export function kept(look: Look, fit: Size, room: Size): Look {
  const lying = upright(fit, look.turns);
  const most = (size: number, room: number) => Math.max(0, (size * look.scale - room) / 2);
  const within = (at: number, most: number) => Math.min(most, Math.max(-most, at)) || 0;
  return { ...look, x: within(look.x, most(lying.width, room.width)), y: within(look.y, most(lying.height, room.height)) };
}

/** Closer or farther by `factor`, with what is at the point `at` staying there. `at` is measured from the window's middle. */
export function zoomed(look: Look, factor: number, at: { x: number; y: number }, most: number): Look {
  const scale = Math.min(most, Math.max(1, look.scale * factor));
  const by = scale / look.scale;
  return { ...look, scale, x: at.x - (at.x - look.x) * by, y: at.y - (at.y - look.y) * by };
}

export interface Box extends Size {
  left: number;
  top: number;
}

/**
 * How something lying at `to` is moved and cut to look as it does in the tile at `from`: as large as
 * covers the tile, and cut to its shape, with corners as round.
 */
export function asIn(from: Box, to: Box, round: number): { transform: string; clipPath: string } {
  const scale = Math.max(from.width / to.width, from.height / to.height);
  const x = from.left + from.width / 2 - (to.left + to.width / 2);
  const y = from.top + from.height / 2 - (to.top + to.height / 2);
  const cut = (all: number, seen: number) => Math.max(0, (all - seen / scale) / 2);
  return {
    transform: `translate(${x}px, ${y}px) scale(${scale})`,
    clipPath: `inset(${cut(to.height, from.height)}px ${cut(to.width, from.width)}px round ${round / scale}px)`,
  };
}

/** What a turn of a wheel or two fingers on a trackpad say. */
export interface Wheel {
  deltaX: number;
  deltaY: number;
  ctrlKey: boolean;
}

/** Whether it is a wheel with notches: whole, large steps, straight up or down. */
export const isNotch = ({ deltaX, deltaY }: Wheel) => deltaX === 0 && Math.abs(deltaY) >= 40 && Number.isInteger(deltaY);

/** How much closer one notch takes one. */
const NOTCH = 1.25;

/** How much closer a turn of the wheel takes one. A pinch on a trackpad comes as small steps with Ctrl held. */
export function factorOf(wheel: Wheel): number {
  const { deltaY } = wheel;
  return isNotch(wheel) ? NOTCH ** (-Math.sign(deltaY) * Math.min(3, Math.max(1, Math.abs(deltaY) / 120))) : Math.exp(-Math.max(-40, Math.min(40, deltaY)) * 0.012);
}
