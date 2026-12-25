// Before a message goes to sea, its copy goes on the shelf. The first bottle is lost, so the
// same message goes again, and the copy is taken down only when the answer is there.
import { Creature, INK } from "../creature.js";
import { between, hump, mix, onCurve, smooth } from "../motion.js";
import { band, CARD, MARGIN, words } from "../scenery.js";
import { paint, type Scene, type Shape } from "../stage.js";

const ROUND = 12;
const SEA = 146;

function bottle(stage: Shape): Shape {
  const all = stage.add("g");
  all.add("path", {
    d: "M-22 -9H8L15 -5H24V5H15L8 9H-22Z",
    fill: "#b8f0d8",
    stroke: INK,
    "stroke-width": 3.5,
    "stroke-linejoin": "round",
  });
  all.add("rect", {
    x: -16,
    y: -5,
    width: 20,
    height: 10,
    fill: "#ffffff",
    stroke: INK,
    "stroke-width": 2,
  });
  all.add("rect", {
    x: 23,
    y: -4,
    width: 6,
    height: 8,
    fill: "#b5651d",
    stroke: INK,
    "stroke-width": 2,
  });
  return all;
}

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 7.6,
  build(stage) {
    band(stage, paint("#ffd6c2", "#131a3e"));
    stage.add("circle", { cx: 210, cy: 60, r: 28, fill: paint("#fff0c9", "#f6efff") });
    band(stage, paint("#3aa6c4", "#0b2c4b"), SEA, 60);
    const waves = [0, 1].map(() =>
      stage.add("path", {
        d: Array.from({ length: 14 }, (_, index) => `M${-100 + index * 42} 0q10 -7 21 0`).join(""),
        fill: "none",
        stroke: paint("#8fd8ea", "#24598a"),
        "stroke-width": 3,
        "stroke-linecap": "round",
      }),
    );
    const fin = stage.add("path", {
      d: "M-16 10Q-6 -20 12 -22Q8 -4 18 10Z",
      fill: "#5d6b86",
      stroke: INK,
      "stroke-width": 4,
      "stroke-linejoin": "round",
    });
    const at_sea = bottle(stage);
    stage.add("path", {
      d: "M-70 204V140Q30 128 84 160L100 204ZM430 204V138Q344 128 296 160L284 204Z",
      fill: paint("#ffe3a0", "#54506f"),
      stroke: INK,
      "stroke-width": 4,
    });
    stage.add("path", {
      d: "M-54 74H18M-48 74V138M12 74V138",
      stroke: paint(INK, "#8b93c4"),
      "stroke-width": 9,
      "stroke-linecap": "round",
    });
    stage.add("path", {
      d: "M-54 74H18",
      stroke: "#d99058",
      "stroke-width": 4,
      "stroke-linecap": "round",
    });
    const copy = stage.add("g");
    copy.add("path", {
      d: "M-20 -34H12L20 -26V0H-20Z",
      fill: "#ffffff",
      stroke: INK,
      "stroke-width": 3.5,
      "stroke-linejoin": "round",
    });
    words(copy, 0, -9, "7", 21, INK);
    stage.add("path", {
      d: "M334 142V96L364 74L394 96V142Z",
      fill: "#ff7b54",
      stroke: INK,
      "stroke-width": 5,
      "stroke-linejoin": "round",
    });
    words(stage, 364, 186, "server", 18, paint(INK, "#ffffff"));
    const flag = stage.add("path", {
      d: "M384 86V40L414 50L384 60",
      fill: "#3edc9b",
      stroke: INK,
      "stroke-width": 4,
      "stroke-linejoin": "round",
    });
    const keeper = new Creature(stage, 371);
    const cell = new Creature(stage, 372);

    return (time, pointer) => {
      const t = time % ROUND;
      for (const [index, wave] of waves.entries())
        wave.set({
          transform: `translate(${Math.sin(time * 0.9 + index * 2) * 12} ${SEA + 14 + index * 26})`,
        });
      const stored = smooth(between(t, 0.5, 1.1));
      const taken = smooth(between(t, 10, 10.6));
      copy.set({
        opacity: t > 0.3 && taken < 1 ? 1 : 0,
        transform: `translate(${mix(40, -18, stored) + taken * 30} ${mix(120, 71, stored) - hump(stored) * 26 - taken * 60}) rotate(${taken * 120}) scale(${1 - taken * 0.6})`,
      });
      // First throw, then the second, then the answer.
      const first = between(t, 1.5, 3.6);
      const second = between(t, 5.4, 7.9);
      const answer = between(t, 8.3, 9.9);
      const bob = Math.sin(time * 3) * 3;
      let at = { x: 0, y: 0, turn: 0 };
      let is_seen = false;
      if (first > 0 && first < 1) {
        at =
          first < 0.35
            ? onCurve([62, 104], [110, 40], [150, SEA + 4], first / 0.35)
            : {
                x: mix(150, 190, (first - 0.35) / 0.65),
                y: SEA + 4 + bob + Math.max(0, first - 0.8) * 160,
                turn: bob * 3,
              };
        is_seen = first < 0.94;
      } else if (second > 0 && second < 1) {
        at =
          second < 0.3
            ? onCurve([62, 104], [110, 40], [150, SEA + 4], second / 0.3)
            : { x: mix(150, 312, smooth((second - 0.3) / 0.7)), y: SEA + 4 + bob, turn: bob * 3 };
        is_seen = true;
      } else if (answer > 0 && answer < 1) {
        at = { x: mix(312, 86, smooth(answer)), y: SEA + 4 + bob, turn: 180 + bob * 3 };
        is_seen = true;
      }
      at_sea.set({
        opacity: is_seen ? 1 : 0,
        transform: `translate(${at.x} ${at.y}) rotate(${at.turn})`,
      });
      const bites = between(t, 2.4, 4.4);
      fin.set({
        opacity: bites > 0 && bites < 1 ? 1 : 0,
        transform: `translate(${mix(300, 150, bites)} ${SEA + 8 - hump(between(t, 3, 3.6)) * 10 + (bites > 0.8 ? (bites - 0.8) * 120 : 0)}) scale(-1 1)`,
      });
      const throws = hump(between(t, 1.3, 1.8)) + hump(between(t, 5.2, 5.7));
      const joy = hump(between(t, 9.9, 10.3)) + hump(between(t, 10.5, 10.9));
      cell.draw(
        {
          x: 48,
          y: SEA + 6 - joy * 18,
          size: 0.95,
          look: [
            t < 1.2 || (t > 10 && t < 10.8) || (t > 4.3 && t < 5) ? -0.9 : 1,
            t > 4.3 && t < 5 ? -0.7 : 0.1,
          ],
          lid: t > 3.7 && t < 5 ? 0.45 : 0,
          turn: throws * -10,
          hand: {
            x: 40 - throws * 20,
            y: -46 - throws * 26,
            reach: Math.max(throws, joy) > 0.05 ? 1 : 0,
          },
          curious: t > 11,
        },
        time,
        pointer,
      );
      const gets = hump(between(t, 7.9, 8.4));
      keeper.draw(
        {
          x: 364,
          y: 139,
          size: 0.64,
          skin: "#ffc93c",
          look: [-1, 0.4],
          hand: { x: -46, y: -30, reach: gets },
        },
        time,
      );
      flag.set({ transform: `rotate(${Math.sin(time * 4) * 3 + gets * 14} 384 86)` });
    };
  },
};

export default scene;
