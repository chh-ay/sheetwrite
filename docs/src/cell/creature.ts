// The cell as a creature: a body, two eyes, and its fill handle, which is its hand
// and can leave the body.
import { clamp, mix } from "./motion.js";
import type { Pointer, Shape } from "./stage.js";

export const INK = "#0b1f17";
export const GREEN = "#3edc9b";
export const WHITE = "#ffffff";

const WIDTH = 72;
const HEIGHT = 50;

export interface Pose {
  /** The middle of its lower edge. */
  readonly x: number;
  readonly y: number;
  readonly size?: number;
  readonly width?: number;
  readonly height?: number;
  readonly outline?: number;
  readonly skin?: string;
  /** Flat when above 0, tall when below. */
  readonly squash?: number;
  /** Degrees. */
  readonly turn?: number;
  /** Degrees, as italic letters lean. */
  readonly lean?: number;
  /** Where it looks, -1 to 1 on both axes. */
  readonly look?: readonly [number, number];
  /** Its eyes: 1 open, 0 asleep. */
  readonly open?: number;
  /** How far the upper lids hang, 0 to 1. */
  readonly lid?: number;
  /** Where the hand is, from the middle of the lower edge; left out, it rests at the corner. */
  readonly hand?: {
    readonly x: number;
    readonly y: number;
    readonly turn?: number;
    readonly reach?: number;
  };
  /** What the cell holds, under its eyes. */
  readonly value?: string;
  readonly valueSize?: number;
  /** Whether it may look at the reader's pointer. */
  readonly curious?: boolean;
  readonly opacity?: number;
}

export class Creature {
  private readonly all: Shape;
  private readonly body: Shape;
  private readonly skin: Shape;
  private readonly value: Shape;
  private readonly hand: Shape;
  private readonly eyes: readonly { eye: Shape; pupil: Shape; lid: Shape; shut: Shape }[];
  private readonly look = { x: 0, y: 0 };
  private is_new = true;

  constructor(
    parent: Shape,
    private readonly seed = 0,
  ) {
    this.all = parent.add("g");
    this.body = this.all.add("g");
    this.skin = this.body.add("rect", { stroke: INK });
    this.value = this.body.add("text", {
      class: "cell-value",
      fill: INK,
      "text-anchor": "middle",
    });
    this.eyes = [0, 1].map(() => {
      const eye = this.body.add("g");
      eye.add("ellipse", { rx: 8.5, ry: 11, fill: WHITE });
      const pupil = eye.add("circle", { r: 5, fill: INK });
      const lid = eye.add("path", { stroke: INK, "stroke-width": 2.5 });
      const shut = this.body.add("path", {
        fill: "none",
        stroke: INK,
        "stroke-width": 4,
        "stroke-linecap": "round",
      });
      return { eye, pupil, lid, shut };
    });
    this.hand = this.all.add("rect", {
      x: -7.5,
      y: -7.5,
      width: 15,
      height: 15,
      fill: INK,
      "stroke-width": 3,
    });
  }

  draw(pose: Pose, time: number, pointer: Pointer = null): void {
    const {
      x,
      y,
      size = 1,
      width = WIDTH,
      height = pose.value === undefined ? HEIGHT : 66,
      outline = 5,
      skin = GREEN,
      turn = 0,
      lean = 0,
      open = 1,
      lid = 0,
      hand,
      value = "",
      opacity = 1,
    } = pose;
    const breath = 0.022 * Math.sin(time * 3.2 + this.seed * 5);
    const squash = (pose.squash ?? 0) + breath;
    const wide = 1 + squash * 0.7;
    const high = 1 - squash;

    this.all.set({ transform: `translate(${x} ${y}) scale(${size})`, opacity });
    this.body.set({
      transform: `rotate(${turn} 0 ${-height / 2}) skewX(${-lean}) scale(${wide} ${high})`,
    });
    this.skin.set({
      x: -width / 2,
      y: -height,
      width,
      height,
      fill: skin,
      "stroke-width": outline,
    });
    this.value.set({ y: -9, "font-size": pose.valueSize ?? 25 });
    this.value.setText(value);

    this.draw_eyes(pose, { width, height, open, lid, skin }, time, pointer);
    this.draw_hand({ width, height, wide, high, turn, lean, skin }, hand);
    this.is_new = false;
  }

  private draw_eyes(
    pose: Pose,
    face: { width: number; height: number; open: number; lid: number; skin: string },
    time: number,
    pointer: Pointer,
  ): void {
    const middle = pose.value === undefined ? -face.height * 0.58 : -face.height + 20;
    let [look_x, look_y] = pose.look ?? [0, 0];
    if (pointer !== null && pose.curious === true) {
      const size = pose.size ?? 1;
      const right = pointer.x - pose.x;
      const down = pointer.y - (pose.y + middle * size);
      const far = Math.max(1, Math.hypot(right, down));
      const share = Math.min(1, far / (40 * size));
      look_x = (right / far) * share;
      look_y = (down / far) * share;
    }
    const pace = this.is_new ? 1 : 0.25;
    this.look.x = mix(this.look.x, look_x, pace);
    this.look.y = mix(this.look.y, look_y, pace);

    const beat = (time * 0.9 + this.seed * 1.7 + 0.4) % 3.1;
    const blink = clamp(Math.abs(beat - 1.5) * 14);
    const seen = face.open * blink;
    const is_shut = seen < 0.2;
    for (const [index, { eye, pupil, lid, shut }] of this.eyes.entries()) {
      const side = (index === 0 ? -1 : 1) * face.width * 0.18;
      eye.set({
        opacity: is_shut ? 0 : 1,
        transform: `translate(${side + this.look.x * 5} ${middle + this.look.y * 4}) scale(1 ${Math.max(0.2, seen)})`,
      });
      pupil.set({ cx: this.look.x * 3.4, cy: this.look.y * 5 });
      const edge = mix(-11, 11, face.lid * 0.8);
      const half = 8.5 * Math.sqrt(Math.max(0, 1 - (edge / 11) ** 2)) + 1;
      lid.set({
        opacity: face.lid > 0.05 ? 1 : 0,
        fill: face.skin,
        d: `M${-half} ${edge}A8.5 11 0 0 1 ${half} ${edge}Z`,
      });
      shut.set({ opacity: is_shut ? 1 : 0, d: `M${side - 8} ${middle + 1}q8 7 16 0` });
    }
  }

  private draw_hand(
    body: {
      width: number;
      height: number;
      wide: number;
      high: number;
      turn: number;
      lean: number;
      skin: string;
    },
    hand: Pose["hand"],
  ): void {
    // The lower right corner, turned about the body's middle.
    const angle = (body.turn * Math.PI) / 180;
    const right = (body.width / 2) * body.wide;
    const down = body.height / 2;
    const corner = {
      x: right * Math.cos(angle) - down * Math.sin(angle),
      y: right * Math.sin(angle) + down * Math.cos(angle) - body.height / 2,
    };
    const reach = hand === undefined ? 0 : (hand.reach ?? 1);
    const at_x = mix(corner.x, hand?.x ?? 0, reach);
    const at_y = mix(corner.y, hand?.y ?? 0, reach);
    this.hand.set({
      stroke: body.skin,
      transform: `translate(${at_x} ${at_y}) rotate(${mix(body.turn, hand?.turn ?? 0, reach)})`,
    });
  }
}

/** Three letters z that rise from a sleeper. */
export class Snore {
  private readonly letters: readonly Shape[];

  constructor(parent: Shape, fill: string) {
    this.letters = [0, 1, 2].map(() =>
      parent.add("text", { class: "cell-value", fill, "text-anchor": "middle" }, "z"),
    );
  }

  draw(x: number, y: number, size: number, time: number, strength = 1): void {
    for (const [index, letter] of this.letters.entries()) {
      const way = (time * 0.35 + index / 3) % 1;
      letter.set({
        x: x + way * 26 * size + Math.sin(way * 7) * 4 * size,
        y: y - way * 40 * size,
        "font-size": (12 + way * 14) * size,
        opacity: strength * Math.min(1, way * 5, (1 - way) * 3),
      });
    }
  }
}
