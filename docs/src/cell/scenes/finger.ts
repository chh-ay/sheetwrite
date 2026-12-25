// Somebody very big touches the sheet: a tap selects, a double tap edits, a drag scrolls, and a
// drag on the handle makes the selection larger.
import { Creature, INK } from "../creature.js";
import { between, hump, mix, quiver, smooth } from "../motion.js";
import { band, CARD, MARGIN, sign } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const EACH = 3;
const ACTS = ["Tap: select", "Double tap: edit", "Drag: scroll", "Drag the handle"] as const;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 3 * EACH + 1.7,
  build(stage) {
    band(stage, paint("#fff1c9", "#20203a"));
    const floor = stage.add("path", {
      d:
        Array.from({ length: 9 }, (_, index) => `M-70 ${-52 + index * 52}H430`).join("") +
        Array.from({ length: 7 }, (_, index) => `M${-62 + index * 82} -60V360`).join(""),
      stroke: paint("#ecd798", "#34345c"),
      "stroke-width": 4,
    });
    const cell = new Creature(stage, 331);
    const caret = stage.add("rect", { width: 4, height: 24, fill: INK });
    const rings = [0, 1].map(() =>
      stage.add("circle", { fill: "none", stroke: "#ff5fa2", "stroke-width": 5 }),
    );
    const finger = stage.add("g");
    finger.add("path", {
      d: "M-24 30Q-24 0 0 0T24 30V210H-24Z",
      fill: "#ffb98a",
      stroke: INK,
      "stroke-width": 5,
    });
    finger.add("path", {
      d: "M-13 22Q-13 8 0 8T13 22V32Q0 40 -13 32Z",
      fill: "#ffe1cc",
      stroke: INK,
      "stroke-width": 3.5,
    });
    finger.add("path", {
      d: "M-10 74Q0 79 10 74M-10 82Q0 87 10 82",
      fill: "none",
      stroke: INK,
      "stroke-width": 3,
      "stroke-linecap": "round",
    });
    const plate = sign(stage, { x: 78, y: 25, width: 208, size: 18, isCode: false });

    return (time, pointer) => {
      const now = Math.floor(time / EACH) % ACTS.length;
      const t = time % EACH;
      plate.text.setText(ACTS[now] ?? "");
      const comes = smooth(between(t, 0.15, 0.7));
      const goes = smooth(between(t, 2.3, 2.85));
      const drags = smooth(between(t, 0.95, 1.8));
      const presses =
        now === 1
          ? hump(between(t, 0.7, 1)) + hump(between(t, 1.05, 1.35))
          : now === 0
            ? hump(between(t, 0.75, 1.15))
            : between(t, 0.7, 0.85) * (1 - between(t, 2, 2.2));
      const home = { x: 164, y: 148 };
      const scrolls = now === 2 ? drags * 104 : 0;
      const grows = now === 3 ? drags * (1 - smooth(between(t, 2.75, 3))) : 0;
      const width = 72 + grows * 71;
      const height = 50 + grows * 30;
      const size = 1.15;
      const x = home.x + (width - 72) * size * 0.5;
      const y = home.y + (height - 50) * size;
      const spot =
        now === 3
          ? { x: home.x + 36 * size + grows * 82, y: home.y + grows * 34 }
          : now === 2
            ? { x: 292, y: 168 - drags * 104 }
            : { x: home.x + 12, y: home.y - 14 };
      // Each picture of the floor is the same after 52, so the scrolled floor can stay.
      floor.set({ transform: `translate(0 ${-(scrolls % 52)})` });
      const is_selected = now !== 0 || t > 0.95;
      const edits = now === 1 && t > 1.3 && t < 2.8;
      cell.draw(
        {
          x,
          y: y - (now === 2 ? Math.sin(drags * Math.PI) * 26 : 0),
          size,
          width,
          height,
          skin: is_selected ? "#3edc9b" : "#ffffff",
          squash:
            (now < 2 ? presses * 0.24 : 0) +
            quiver(between(t, now === 1 ? 1.35 : 1.15, 2.2)) * (now < 2 ? 0.1 : 0),
          look: [
            t > 0.4 && t < 2.6 ? Math.max(-1, Math.min(1, (spot.x - x) / 60)) : 0,
            t < 2.6 ? (now === 2 ? 0.8 - drags * 1.4 : 0.7) : 0,
          ],
          open: is_selected ? (edits ? 0.75 : 1) : 0,
          curious: t > 2.5,
        },
        time,
        pointer,
      );
      caret.set({ opacity: edits && Math.floor(time * 3) % 2 === 0 ? 1 : 0, x: x + 26, y: y - 42 });
      finger.set({
        transform: `translate(${mix(330, spot.x, comes) + goes * 90} ${mix(230, spot.y, comes) + goes * 150 + (1 - Math.min(1, presses)) * 9 * comes}) rotate(${-14 + (1 - comes) * -10})`,
      });
      for (const [index, ring] of rings.entries()) {
        const starts = now === 1 ? 0.85 + index * 0.35 : 0.9;
        const out = between(t, starts, starts + 0.5);
        ring.set({
          cx: spot.x,
          cy: spot.y + 8,
          r: 8 + out * 40,
          opacity: out > 0 && out < 1 && (now === 1 || index === 0) && now !== 2 ? 1 - out : 0,
        });
      }
    };
  },
};

export default scene;
