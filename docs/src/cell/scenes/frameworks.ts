// Four houses in the colors of React, Vue, Svelte and TypeScript, and it is at home in each.
import { Creature, INK } from "../creature.js";
import { between, chance, hump, mix, quiver, smooth } from "../motion.js";
import { paint, type Scene } from "../stage.js";

const STREET = 178;
const BEAT = 1.6;
const HOUSES = [
  { x: 48, wall: "#58c4dc", roof: "M-43 0L0 -47L43 0Z" },
  { x: 136, wall: "#42d392", roof: "M-43 0A43 43 0 0 1 43 0Z" },
  { x: 224, wall: "#ff5a2b", roof: "M-43 0V-34L-14 0V-34L14 0V-34L43 0Z" },
  { x: 312, wall: "#3d7df0", roof: "M-43 0V-20H-23V-40H-3V-20H43V0Z" },
] as const;
/** There and back. */
const ROUND = [0, 1, 2, 3, 2, 1] as const;

const scene: Scene = {
  width: 360,
  height: 204,
  still: 3.45,
  build(stage) {
    stage.add("rect", { width: 360, height: 204, fill: paint("#efe7ff", "#1c1546") });
    for (let star = 0; star < 24; star++) {
      stage.add("circle", {
        cx: chance(star + 7) * 360,
        cy: chance(star + 31) * 90,
        r: 0.7 + chance(star + 77),
        fill: paint("transparent", "#d9ceff"),
      });
    }
    stage.add("circle", { cx: 300, cy: 42, r: 70, fill: paint("#ddcdff", "#2b2164") });
    stage.add("circle", { cx: 300, cy: 42, r: 34, fill: paint("#cbb4ff", "#f3ecff") });
    const clouds = [0, 1].map((index) =>
      stage.add("path", {
        d: "M0 0h70a13 13 0 0 0 -13 -13a20 20 0 0 0 -36 -4a15 15 0 0 0 -21 17Z",
        fill: paint("#ffffff", "#3a2f7d"),
        "data-index": index,
      }),
    );
    stage.add("rect", { y: STREET, width: 360, height: 26, fill: paint("#6a4bd8", "#0e0a2b") });
    const homes = HOUSES.map(({ x, wall, roof }) => {
      const house = stage.add("g", { transform: `translate(${x} ${STREET})` }).add("g");
      const hat = house.add("path", { d: roof, fill: paint(INK, "#0a0720") });
      house.add("rect", { x: -38, y: -79, width: 76, height: 79, fill: wall });
      const window_pane = house.add("rect", {
        x: -29,
        y: -58,
        width: 58,
        height: 42,
        stroke: paint(INK, "#0a0720"),
        "stroke-width": 4,
      });
      return { house, hat, window_pane };
    });
    const cell = new Creature(stage, 2);

    return (time, pointer) => {
      const turn = Math.floor(time / BEAT);
      const from = ROUND[turn % ROUND.length] ?? 0;
      const to = ROUND[(turn + 1) % ROUND.length] ?? 0;
      const share = (time / BEAT) % 1;
      const jump = between(share, 0.52, 0.94);
      const is_flying = jump > 0 && jump < 1;
      const side = Math.sign(to - from);

      for (const [index, { house, hat, window_pane }] of homes.entries()) {
        const bump = index === from ? quiver(share) * 0.1 : 0;
        const off = index === from ? hump(between(share, 0, 0.28)) * 15 : 0;
        const out = index === from ? hump(between(share, 0.5, 0.8)) * 22 : 0;
        house.set({ transform: `scale(${1 + bump} ${1 - bump})` });
        hat.set({
          transform: `translate(${out * side * 0.4} ${-78 - off - out}) rotate(${out * side * 0.7})`,
        });
        const is_home = index === from && !is_flying;
        window_pane.set({ fill: is_home ? "#ffe27a" : paint("#22352c", "#161034") });
      }
      for (const [index, cloud] of clouds.entries()) {
        const way = (time * (5 + index * 3) + index * 260 + 60) % 470;
        cloud.set({ transform: `translate(${way - 90} ${index === 0 ? 48 : 30})` });
      }

      const start = HOUSES[from]?.x ?? 0;
      const goal = HOUSES[to]?.x ?? 0;
      const knock = hump(between(share, 0.14, 0.4));
      cell.draw(
        {
          x: mix(start, goal, smooth(jump)),
          y: STREET - 18 - hump(jump) * 96,
          size: 0.62,
          squash: quiver(share) * 0.24 + hump(between(share, 0.4, 0.56)) * 0.24 - hump(jump) * 0.12,
          turn: hump(jump) * 18 * side,
          look: is_flying ? [side, 0.4] : [0, 0],
          curious: !is_flying,
          hand: {
            x: 40,
            y: -48,
            turn: Math.sin(time * 14) * 24,
            reach: is_flying ? hump(jump) * 0.6 : knock,
          },
        },
        time,
        pointer,
      );
    };
  },
};

export default scene;
