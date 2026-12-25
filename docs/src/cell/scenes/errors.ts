// An error is a cold. A1 sneezes, B1 catches it, and C1 wears a mask: IFERROR.
import { Creature, GREEN, INK, WHITE } from "../creature.js";
import { between, chance, hump, mix, onCurve, quiver, slowDown, smooth } from "../motion.js";
import { band, CARD, MARGIN, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const ROUND = 11;
const SEAT = 140;
const SICK = "#ff8d7a";
const PATIENTS = [
  { x: -2, name: "A1", formula: "=1/0", ill: 1.9, sneezes: 1.75 },
  { x: 158, name: "B1", formula: "=A1*2", ill: 3, sneezes: 4.6 },
  { x: 332, name: "C1", formula: "=IFERROR(B1,0)", ill: 99, sneezes: 99 },
] as const;
const CURED = 9.3;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 6.6,
  build(stage) {
    band(stage, paint("#dff3e4", "#16283a"));
    band(stage, paint("#c9ead3", "#1c3147"), 0, 26);
    stage.add("path", {
      d: "M150 26v16M166 26v16M-70 26H430",
      stroke: paint("#a9d8b8", "#2b4763"),
      "stroke-width": 3,
    });
    for (const x of [70, 246]) {
      stage.add("path", {
        d: `M${x - 7} 52h14v12h12v14h-12v12h-14v-12h-12v-14h12Z`,
        fill: paint("#ffffff", "#24405c"),
      });
    }
    band(stage, paint("#8f6a4f", "#0d1826"), SEAT, 70);
    band(stage, paint("#a97f60", "#132335"), SEAT, 7);
    for (const { x, name, formula } of PATIENTS) {
      words(stage, x, SEAT + 28, name, 17, "#ffffff");
      words(stage, x, SEAT + 50, formula, 17, "#ffffff", true);
    }
    const cells = PATIENTS.map((_, index) => new Creature(stage, 41 + index));
    const mask = stage.add("g");
    mask.add("path", {
      d: "M-46 -24L-30 -26M46 -24L30 -26",
      stroke: INK,
      "stroke-width": 3,
    });
    mask.add("path", {
      d: "M-31 -29Q0 -35 31 -29V-10Q0 6 -31 -10Z",
      fill: WHITE,
      stroke: INK,
      "stroke-width": 3.5,
      "stroke-linejoin": "round",
    });
    const folds = mask.add("path", {
      d: "M-22 -21H22M-22 -13H22",
      stroke: "#b9d3e6",
      "stroke-width": 2.5,
    });
    const result = words(mask, 0, -8, "0", 21, INK);
    const germs = Array.from({ length: 14 }, (_, index) => {
      const germ = stage.add("g");
      germ.add("path", {
        d: "M0 -8V8M-8 0H8M-5.5 -5.5L5.5 5.5M-5.5 5.5L5.5 -5.5",
        stroke: "#5fae2e",
        "stroke-width": 2.5,
        "stroke-linecap": "round",
      });
      germ.add("circle", { r: 5, fill: "#8bdc4a" });
      return { germ, flight: index < 7 ? 0 : 1, number: index % 7 };
    });

    return (time, pointer) => {
      const t = time % ROUND;
      for (const [index, cell] of cells.entries()) {
        const patient = PATIENTS[index];
        if (patient === undefined) continue;

        const is_ill = t > patient.ill && t < CURED;
        const draws_breath = smooth(between(t, patient.sneezes - 0.9, patient.sneezes - 0.1));
        const sneeze = between(t, patient.sneezes - 0.06, patient.sneezes + 0.45);
        const breath = t < patient.sneezes ? draws_breath : 0;
        const shiver = is_ill ? Math.sin(time * 34) * 1.1 : 0;
        const shock = quiver(between(t, patient.ill, patient.ill + 1)) * 5;
        const is_masked = index === 2;
        const bounced = is_masked ? quiver(between(t, 5.5, 6.4)) : 0;
        const well = hump(between(t, CURED, CURED + 0.5));
        cell.draw(
          {
            x: patient.x + shiver + shock + bounced * 5,
            y: SEAT - well * 14,
            size: 1.2,
            width: 92,
            skin: is_ill ? SICK : GREEN,
            value: is_masked ? "" : is_ill ? "#DIV/0!" : "…",
            valueSize: is_ill ? 18 : 25,
            squash: -breath * 0.16 + hump(sneeze) * 0.3,
            turn: -breath * 8 + hump(sneeze) * 14,
            look: is_masked
              ? [t > 4.6 && t < 5.8 ? -1 : 0, 0]
              : [index === 0 ? (t < 3 ? 1 : 0) : t < 3 ? -1 : 0.9, breath > 0.3 ? -1 : 0],
            open: hump(sneeze) > 0.3 || breath > 0.75 ? 0 : 1,
            lid: is_ill ? 0.55 : 0,
            hand: is_masked
              ? { x: 62, y: -46, turn: -12, reach: smooth(between(t, 6.1, 6.4)) * (t < 9 ? 1 : 0) }
              : { x: 26, y: -34, reach: breath * 0.9 },
            curious: is_masked && t > 7,
          },
          time,
          pointer,
        );
      }
      const is_safe = t > 6.1 && t < 10;
      folds.set({ opacity: is_safe ? 0 : 1 });
      result.set({ opacity: is_safe ? 1 : 0 });
      mask.set({
        transform: `translate(${332 + quiver(between(t, 5.5, 6.4)) * 5} ${SEAT - 2}) scale(1.2)`,
      });

      for (const { germ, flight, number } of germs) {
        const from = PATIENTS[flight];
        const to = PATIENTS[flight + 1];
        if (from === undefined || to === undefined) continue;

        const start = from.sneezes + number * 0.035;
        const way = between(t, start, start + 0.85 + chance(number) * 0.3);
        const spread = (chance(number + 7) - 0.5) * 58;
        const at = onCurve(
          [from.x + 44, SEAT - 40],
          [(from.x + to.x) / 2, SEAT - 118 + spread],
          [to.x - 32, SEAT - 40 + spread * 0.5],
          slowDown(way),
        );
        // The mask sends them back.
        const back = flight === 1 ? between(t, start + 1, start + 1.9) : 0;
        germ.set({
          opacity: way > 0 && (way < 1 || (back > 0 && back < 1)) ? 1 - back : 0,
          transform: `translate(${at.x - slowDown(back) * 70} ${mix(at.y, at.y + spread * 1.4 + 20, back)}) rotate(${time * 160 + number * 50}) scale(${0.8 + chance(number + 3) * 0.5})`,
        });
      }
    };
  },
};

export default scene;
