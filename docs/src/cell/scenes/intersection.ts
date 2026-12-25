// Two beams of light over cells that sleep. Where they cross, one wakes up: that is what a
// space between two ranges asks for.
import { Creature, GREEN, INK } from "../creature.js";
import { between, hump, smooth, spring } from "../motion.js";
import { band, CARD, MARGIN, sign, stars } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const ROUND = 9;
const COLUMNS = [-6, 86, 178, 270, 362] as const;
const ROWS = [92, 140, 188] as const;
const MET = { row: 1, column: 3 };

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 4.6,
  build(stage) {
    band(stage, paint("#3b3f8f", "#12122e"));
    stars(stage, 30, 5);
    const across = stage.add("path", { fill: "#ffd84d" });
    const down = stage.add("path", { fill: "#6fe0ff" });
    const both = stage.add("rect", { fill: "#ffffff" });
    const sleepers = ROWS.flatMap((y, row) =>
      COLUMNS.map((x, column) => ({
        x,
        y,
        row,
        column,
        cell: new Creature(stage, row * 5 + column),
      })),
    );
    const lamp = (fill: string) => {
      const one = stage.add("g");
      one.add("path", {
        d: "M-30 -11H-6L8 -19V19L-6 11H-30Z",
        fill,
        stroke: INK,
        "stroke-width": 4,
        "stroke-linejoin": "round",
      });
      return one;
    };
    const left_lamp = lamp("#ffc93c");
    const top_lamp = lamp("#58c4dc");
    const plate = sign(stage, { x: 92, y: 26, width: 178, text: "=A2:E2 D1:D3" });

    return (time, pointer) => {
      const t = time % ROUND;
      const off = smooth(between(t, 7.6, 8.2));
      const row_beam = smooth(between(t, 0.6, 1.4)) * (1 - off);
      const column_beam = smooth(between(t, 1.9, 2.7)) * (1 - off);
      const lit_row = ROWS[MET.row] ?? 0;
      const lit_column = COLUMNS[MET.column] ?? 0;
      const shake = Math.sin(time * 1.3) * 1.5;
      across.set({
        d: `M-52 ${lit_row - 30}L${-52 + row_beam * 490} ${lit_row - 46 + shake}V${lit_row + 8 + shake}L-52 ${lit_row - 10}Z`,
        opacity: row_beam > 0 ? 0.85 : 0,
      });
      down.set({
        d: `M${lit_column - 12} 34L${lit_column - 38 + shake} ${34 + column_beam * 180}H${lit_column + 38 + shake}L${lit_column + 12} 34Z`,
        opacity: column_beam > 0 ? 0.85 : 0,
      });
      const crossed = spring(between(t, 2.6, 3.2)) * (1 - off);
      both.set({
        x: lit_column - 37 * crossed,
        y: lit_row - 21 - 28 * crossed,
        width: 74 * crossed,
        height: 57 * crossed,
        opacity: crossed > 0.02 ? 1 : 0,
      });
      left_lamp.set({
        transform: `translate(-46 ${lit_row - 20}) rotate(${(1 - smooth(between(t, 0.2, 0.7)) * (1 - off)) * 50})`,
      });
      top_lamp.set({
        transform: `translate(${lit_column} 26) rotate(${90 + (1 - smooth(between(t, 1.5, 2)) * (1 - off)) * -50})`,
      });
      plate.text.setText(t < 0.6 ? "" : t < 1.9 ? "=A2:E2" : "=A2:E2 D1:D3");

      for (const { x, y, row, column, cell } of sleepers) {
        const is_met = row === MET.row && column === MET.column;
        const woken = is_met ? smooth(between(t, 2.8, 3)) * (1 - smooth(between(t, 7.8, 8))) : 0;
        // Those that only one beam touches turn over and sleep on.
        const is_touched =
          (row === MET.row && row_beam > column * 0.2) ||
          (column === MET.column && column_beam > row * 0.3);
        const stir = is_met ? 0 : is_touched ? Math.sin(time * 2.4 + column) * 0.04 : 0;
        const joy = is_met ? hump(between(t, 3.1, 3.6)) + hump(between(t, 3.7, 4.2)) : 0;
        cell.draw(
          {
            x,
            y: y - joy * 16,
            size: is_met ? 0.72 + woken * 0.12 : 0.68,
            skin: woken > 0.5 ? GREEN : is_touched ? "#8f94d8" : paint("#6468bd", "#3a3d78"),
            open: woken,
            squash: stir,
            hand: {
              x: 46,
              y: -58 + Math.sin(time * 11) * 4,
              turn: Math.sin(time * 11) * 18,
              reach: is_met ? smooth(between(t, 4.2, 4.4)) * (1 - smooth(between(t, 6, 6.2))) : 0,
            },
            curious: is_met && t > 4.4,
          },
          time * (is_met ? 1 : 0.5) + column,
          pointer,
        );
      }
    };
  },
};

export default scene;
