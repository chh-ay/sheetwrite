// Two threads are two floors. Upstairs the cell looks after the visitor; downstairs its
// colleague paints, whatever happens upstairs.
import { Creature, INK } from "../creature.js";
import { between, mix, smooth } from "../motion.js";
import { band, CARD, MARGIN, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const ROUND = 6;
const UP = 92;
const DOWN = 194;
const STRIPES = ["#ff5fa2", "#ffc93c", "#3edc9b", "#58c4dc", "#b99bff"] as const;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 4.1,
  build(stage) {
    band(stage, paint("#bfe9ff", "#152a52"), 0, 100);
    band(stage, paint("#6a4f8f", "#1a1030"), 100, 104);
    band(stage, INK, 95, 10);
    words(stage, 24, 28, "main thread", 18, paint(INK, "#ffffff"));
    words(stage, 24, 131, "worker", 18, "#ffffff");
    // The tube between them.
    stage.add("path", { d: "M206 60V186", stroke: INK, "stroke-width": 38 });
    stage.add("path", {
      d: "M206 57V189",
      stroke: paint("#e4f5ff", "#33507f"),
      "stroke-width": 29,
    });
    const order = stage.add("g");
    order.add("rect", {
      x: -10,
      y: -13,
      width: 20,
      height: 26,
      fill: "#ffffff",
      stroke: INK,
      "stroke-width": 3,
    });
    order.add("path", { d: "M-5 -6H5M-5 0H5M-5 6H2", stroke: "#7d8a9f", "stroke-width": 2.5 });
    stage.add("rect", {
      x: 244,
      y: 14,
      width: 108,
      height: 68,
      fill: "#ffffff",
      stroke: INK,
      "stroke-width": 5,
    });
    const shown = STRIPES.map((fill, index) =>
      stage.add("rect", { x: 250 + index * 19.2, y: 20, width: 19.2, height: 56, fill }),
    );
    stage.add("path", {
      d: "M262 196L278 128M352 196L336 128",
      stroke: INK,
      "stroke-width": 6,
      "stroke-linecap": "round",
    });
    stage.add("rect", {
      x: 252,
      y: 114,
      width: 108,
      height: 62,
      fill: "#ffffff",
      stroke: INK,
      "stroke-width": 5,
    });
    const painted = STRIPES.map((fill, index) =>
      stage.add("rect", { x: 258 + index * 19.2, y: 120, height: 50, fill }),
    );
    const front = new Creature(stage, 221);
    const visitor = new Creature(stage, 222);
    const painter = new Creature(stage, 223);
    const brush = stage.add("g");
    brush.add("path", {
      d: "M0 0L22 -20",
      stroke: "#b5651d",
      "stroke-width": 6,
      "stroke-linecap": "round",
    });
    const tip = brush.add("path", {
      d: "M18 -21L25 -30L34 -32L31 -23L23 -15Z",
      stroke: INK,
      "stroke-width": 2.5,
    });

    return (time, pointer) => {
      const t = time % ROUND;
      const sent = smooth(between(t, 0.5, 1.3));
      order.set({
        opacity: t < 1.4 ? 1 : 0,
        transform: `translate(206 ${mix(66, 176, sent)}) rotate(${sent * 180})`,
      });
      const paints = between(t, 1.6, 4.4);
      const at = paints * STRIPES.length;
      for (const [index, stripe] of painted.entries())
        stripe.set({
          width: 19.2 * Math.min(1, Math.max(0, at - index)),
          opacity: t > 5.5 ? 1 - between(t, 5.5, 5.9) : 1,
        });
      for (const [index, stripe] of shown.entries())
        stripe.set({ opacity: t > 4.7 + index * 0.06 || t < 0.4 ? 1 : 0.15 });
      const wipe = Math.sin(time * 15) * 13;
      const busy = t > 1.6 && t < 4.4;
      const hand = { x: 256 + at * 19.2, y: 146 + wipe };
      const x = mix(226, 268, paints);
      painter.draw(
        {
          x,
          y: DOWN + 5,
          size: 0.92,
          skin: "#ffb04d",
          look: [busy ? 1 : 0, busy ? wipe / 30 : 0],
          hand: {
            x: (hand.x - 24 - x) / 0.92,
            y: (hand.y + 24 - DOWN - 5) / 0.92,
            reach: busy ? 1 : 0,
          },
          squash: busy ? Math.sin(time * 15) * 0.04 : 0,
          open: t < 0.9 || t > 5.6 ? 0 : 1,
        },
        time,
      );
      brush.set({ opacity: busy ? 1 : 0, transform: `translate(${hand.x - 26} ${hand.y + 24})` });
      tip.set({ fill: STRIPES[Math.min(4, Math.floor(at))] ?? "" });
      const waves = between(t, 1.6, 1.8) * (1 - between(t, 4.4, 4.7));
      front.draw(
        {
          x: 136,
          y: UP + 4,
          size: 0.92,
          look: [t < 1.4 ? 1 : -1, t < 1.4 ? 0.3 : 0],
          hand:
            t < 1.4
              ? { x: 48, y: -36, reach: 1 - between(t, 0.6, 1) }
              : { x: -42, y: -56 + Math.sin(time * 11) * 7, reach: waves },
          curious: t > 4.8,
        },
        time,
        pointer,
      );
      const hop = t > 1.8 && t < 4.4 ? Math.abs(Math.sin(time * 5)) : 0;
      visitor.draw(
        {
          x: 30,
          y: UP + 4 - hop * 12,
          size: 0.8,
          skin: "#ff8fa8",
          look: [1, 0],
          squash: -hop * 0.08,
          hand: { x: 40, y: -54 + Math.sin(time * 9 + 1) * 7, reach: waves },
        },
        time,
      );
    };
  },
};

export default scene;
