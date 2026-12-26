// How things move: each function takes a share of a movement, 0 to 1, and gives how far it is.

export const clamp = (value: number, least = 0, most = 1): number =>
  Math.min(most, Math.max(least, value));

export const mix = (from: number, to: number, share: number): number => from + (to - from) * share;

/** How much of the time from `start` to `end` has passed. */
export const between = (time: number, start: number, end: number): number =>
  clamp((time - start) / (end - start));

export const smooth = (share: number): number => share * share * (3 - 2 * share);
export const speedUp = (share: number): number => share ** 3;
export const slowDown = (share: number): number => 1 - (1 - share) ** 3;

/** Shoots past the end and swings back. */
export const spring = (share: number): number =>
  share <= 0 ? 0 : share >= 1 ? 1 : 1 - Math.exp(-6 * share) * Math.cos(12 * share);

/** Up and down again, as a jump is. */
export const hump = (share: number): number => Math.sin(clamp(share) * Math.PI);

/** Shakes that die away after `share` begins. */
export const quiver = (share: number): number =>
  share <= 0 ? 0 : Math.sin(share * 18) * Math.exp(-share * 5);

/** The same number between 0 and 1 for the same seed. */
export function chance(seed: number): number {
  const value = Math.sin(seed * 127.1 + 311.7) * 43_758.5453;
  return value - Math.floor(value);
}

/** The angle, in degrees, and the place on a curve from one point to another over a third. */
export function onCurve(
  from: readonly [number, number],
  over: readonly [number, number],
  to: readonly [number, number],
  share: number,
): { x: number; y: number; turn: number } {
  const rest = 1 - share;
  const at = (axis: 0 | 1): number =>
    rest * rest * from[axis] + 2 * rest * share * over[axis] + share * share * to[axis];
  const slope = (axis: 0 | 1): number =>
    2 * rest * (over[axis] - from[axis]) + 2 * share * (to[axis] - over[axis]);
  return { x: at(0), y: at(1), turn: (Math.atan2(slope(1), slope(0)) * 180) / Math.PI };
}
