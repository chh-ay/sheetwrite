// A function is a machine: values go in, and the cell with the formula gets the result.
import { Creature, INK } from "../creature.js";
import { between, hump, mix, onCurve, slowDown, smooth, spring } from "../motion.js";
import { band, sign, stars, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const EACH = 6;
const FLOOR = 184;
const FUNNEL = { x: 152, y: 66 };
const PIPE = { x: 287, y: 82 };
const CELL = { x: 358, size: 1.15 };
const SKINS = ["#ff8fa8", "#ffc93c", "#58c4dc"] as const;

/** `stays` names the value that a machine keeps when it throws the others out again. */
const FUNCTIONS: readonly {
  name: string;
  formula: string;
  put: readonly string[];
  out: string;
  stays?: number;
}[] = [
  { name: "SUM", formula: "=SUM(3,4,5)", put: ["3", "4", "5"], out: "12" },
  { name: "MAX", formula: "=MAX(2,8,6)", put: ["2", "8", "6"], out: "8", stays: 1 },
  { name: "UPPER", formula: '=UPPER("hi")', put: ["hi"], out: "HI" },
];

const scene: Scene = {
  still: 11,
  build(stage) {
    band(stage, paint("#c9b8ff", "#1b1440"));
    stars(stage, 26, 33, 130);
    band(stage, paint("#7a5be0", "#0f0a26"), FLOOR - 6);

    const machine = stage.add("g");
    machine.add("ellipse", {
      cx: FUNNEL.x,
      cy: FUNNEL.y,
      rx: 38,
      ry: 7,
      fill: "#05070f",
      stroke: INK,
      "stroke-width": 4,
    });
    const visitors = SKINS.map((_, index) => new Creature(stage, 210 + index));

    const front = stage.add("g");
    front.add("path", {
      d: `M${FUNNEL.x - 38} ${FUNNEL.y}Q${FUNNEL.x} ${FUNNEL.y + 14} ${FUNNEL.x + 38} ${FUNNEL.y}L${FUNNEL.x + 18} 92H${FUNNEL.x - 18}Z`,
      fill: "#8fa3c8",
      stroke: INK,
      "stroke-width": 4,
      "stroke-linejoin": "round",
    });
    for (const [stroke, width] of [
      [INK, 24],
      ["#8fa3c8", 16],
    ] as const) {
      front.add("path", {
        d: `M262 128H${PIPE.x}V${PIPE.y}`,
        fill: "none",
        stroke,
        "stroke-width": width,
        "stroke-linejoin": "round",
      });
    }
    front.add("path", {
      d: `M${PIPE.x - 14} ${PIPE.y}h28`,
      stroke: INK,
      "stroke-width": 6,
      "stroke-linecap": "round",
    });
    front.add("rect", {
      x: 104,
      y: 88,
      width: 164,
      height: FLOOR - 88,
      fill: "#ff6b4a",
      stroke: INK,
      "stroke-width": 5,
    });
    front.add("rect", {
      x: 114,
      y: 98,
      width: 144,
      height: 44,
      fill: "#ffffff",
      stroke: INK,
      "stroke-width": 3.5,
    });
    const name = words(front, 186, 131, "", 32, INK);
    const lamps = SKINS.map((_, index) =>
      front.add("circle", { cx: 130 + index * 26, cy: 162, r: 8, stroke: INK, "stroke-width": 3 }),
    );
    const button = front.add("circle", {
      cy: 162,
      fill: "#e8372c",
      stroke: INK,
      "stroke-width": 3,
    });

    const formula = sign(stage, { x: 262, y: 26, width: 186, size: 23 });
    const cell = new Creature(stage, 201);
    const result = stage.add("g");
    result.add("circle", { r: 21, fill: "#ffe06b", stroke: INK, "stroke-width": 4 });
    const big = words(result, 0, 8, "", 22, INK);

    return (time, pointer) => {
      const shown = FUNCTIONS[Math.floor(time / EACH) % FUNCTIONS.length] ?? FUNCTIONS[0]!;
      const t = time % EACH;
      name.setText(shown.name);
      formula.text.setText(shown.formula);
      big.setText(shown.out);

      const works = between(t, 2.5, 3.5);
      const shake = works > 0 && works < 1 ? Math.sin(time * 55) * 1.8 * hump(works) : 0;
      const move = { transform: `translate(${shake} ${Math.abs(shake) * -0.6})` };
      machine.set(move);
      front.set(move);

      for (const [index, visitor] of visitors.entries()) {
        const place = (index - (shown.put.length - 1) / 2) * 50 + 14;
        const starts = 0.6 + index * 0.45;
        const into = between(t, starts, starts + 0.7);
        const lamp = lamps[index];
        lamp?.set({
          fill: into === 1 && t < 5.6 ? "#ffe06b" : "#7d2a1c",
          opacity: index < shown.put.length ? 1 : 0,
        });
        const is_thrown = shown.stays !== undefined && shown.stays !== index;
        const back = is_thrown ? between(t, 3.4 + index * 0.12, 4.1 + index * 0.12) : 0;
        const is_out = back > 0;
        const way = is_out ? 1 - slowDown(back) : smooth(into);
        const at = onCurve(
          [place, FLOOR],
          [mix(place, FUNNEL.x, 0.6), -30],
          [FUNNEL.x, FUNNEL.y + 40],
          way,
        );
        const leaves = smooth(between(t, 5.3, 5.9));
        const arrives = 1 - slowDown(between(t, 0, 0.45));
        const is_inside = into === 1 && !is_out;
        visitor.draw(
          {
            x: at.x - arrives * 120 - (is_out ? leaves * 130 : 0),
            y: at.y - hump(leaves) * (is_out ? 8 : 0),
            size: 0.62 * (1 - 0.5 * way ** 5),
            skin: SKINS[index] ?? SKINS[0],
            value: shown.put[index] ?? "",
            valueSize: 34,
            turn: is_out ? -way * 200 : hump(way) * 18,
            squash: is_out && back === 1 ? 0 : -0.12 * hump(way),
            lid: is_out && back === 1 ? 0.6 : 0,
            look: is_out ? [1, -0.2] : [0.8, -0.5],
            opacity: index < shown.put.length && !is_inside ? 1 : 0,
          },
          time,
        );
      }

      const press = hump(between(t, 2.15, 2.75));
      button.set({ cx: 242, r: 10 - (press > 0.8 ? 2 : 0) });

      const flies = between(t, 3.5, 4.15);
      const arc = onCurve(
        [PIPE.x, PIPE.y + 14],
        [PIPE.x + 30, 20],
        [CELL.x, FLOOR - 44],
        smooth(flies),
      );
      result.set({
        opacity: flies > 0 && flies < 1 ? 1 : 0,
        transform: `translate(${arc.x} ${arc.y}) rotate(${mix(-40, 0, flies)})`,
      });

      const has_result = flies === 1 && t < 5.75;
      const joy = spring(between(t, 4.15, 4.9));
      const jumps = hump(between(t, 4.35, 4.8)) * 16;
      cell.draw(
        {
          x: CELL.x,
          y: FLOOR + 4 - jumps,
          size: CELL.size * (has_result ? 0.9 + joy * 0.14 : 1),
          value: has_result ? shown.out : "...",
          valueSize: has_result ? 31 : 25,
          squash: has_result ? 0.25 * (1 - joy) : 0,
          look: t < 2 || (t > 2.5 && t < 4.1) ? [-1, -0.3] : [0, 0],
          hand: {
            x: (242 - CELL.x) / CELL.size,
            y: (162 - FLOOR) / CELL.size,
            reach: smooth(press),
          },
          curious: t > 4.3,
        },
        time,
        pointer,
      );
    };
  },
};

export default scene;
