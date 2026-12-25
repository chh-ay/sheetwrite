// A number format is a mirror: the cell stays 0.5, and each mirror shows it another way.
import { Creature, INK } from "../creature.js";
import { between, hump, mix, smooth } from "../motion.js";
import { band, CARD, MARGIN, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const EACH = 2.2;
const FLOOR = 160;
const MIRRORS = [
  { x: -8, code: "0%", shows: "50%", skin: "#ff8fa8", width: 72, height: 66 },
  { x: 117, code: "$0.00", shows: "$0.50", skin: "#ffc93c", width: 92, height: 58 },
  { x: 243, code: "# ?/?", shows: "1/2", skin: "#8fe36a", width: 60, height: 80 },
  { x: 368, code: "h:mm", shows: "12:00", skin: "#b99bff", width: 88, height: 62 },
] as const;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: EACH + 1.4,
  build(stage) {
    band(stage, paint("#ffd3b5", "#2c1226"));
    for (let stripe = 0; stripe < 13; stripe++)
      stage.add("rect", {
        x: -70 + stripe * 40,
        y: 0,
        width: 20,
        height: FLOOR,
        fill: paint("#ffc6a2", "#34172e"),
      });
    band(stage, paint("#b8483f", "#14060f"), FLOOR, 50);
    const twins = MIRRORS.map(({ x, code }, index) => {
      stage.add("path", {
        d: `M${x - 52} ${FLOOR + 2}V54Q${x - 52} 12 ${x} 12T${x + 52} 54V${FLOOR + 2}Z`,
        fill: paint("#e8f7ff", "#3d4b7e"),
        stroke: INK,
        "stroke-width": 11,
        "stroke-linejoin": "round",
      });
      stage.add("path", {
        d: `M${x - 52} ${FLOOR + 2}V54Q${x - 52} 12 ${x} 12T${x + 52} 54V${FLOOR + 2}Z`,
        fill: "none",
        stroke: "#ffc93c",
        "stroke-width": 5,
        "stroke-linejoin": "round",
      });
      stage.add("path", {
        d: `M${x - 36} 66L${x - 18} 40M${x - 36} 84L${x - 6} 40`,
        stroke: paint("#ffffff", "#5a6aa3"),
        "stroke-width": 5,
        "stroke-linecap": "round",
      });
      const twin = new Creature(stage, 311 + index);
      words(stage, x, 38, code, 18, paint(INK, "#ffffff"), true);
      return twin;
    });
    const cell = new Creature(stage, 320);

    return (time, pointer) => {
      const count = MIRRORS.length;
      const now = Math.floor(time / EACH) % count;
      const t = time % EACH;
      const from = MIRRORS[(now + count - 1) % count] ?? MIRRORS[0];
      const to = MIRRORS[now] ?? MIRRORS[0];
      const way = smooth(between(t, 0, 0.7));
      const walks = way > 0 && way < 1;
      const x = mix(from.x, to.x, way);
      const wave = Math.sin(time * 10) * 6;
      const waves = between(t, 0.9, 1.1) * (1 - between(t, 1.9, 2.1));
      for (const [index, twin] of twins.entries()) {
        const mirror = MIRRORS[index] ?? MIRRORS[0];
        const near = smooth(1 - Math.min(1, Math.abs(x - mirror.x) / 80));
        twin.draw(
          {
            x: mirror.x,
            y: FLOOR + 64 - near * 78,
            size: 0.9,
            width: mirror.width,
            height: mirror.height,
            skin: mirror.skin,
            value: mirror.shows,
            valueSize: 23,
            look: [0, 0.6],
            hand: { x: -mirror.width / 2 - 2, y: -mirror.height + 4 + wave, reach: waves },
            opacity: near > 0.02 ? 1 : 0,
          },
          time,
        );
      }
      // The floor lies over the feet of the mirrors.
      cell.draw(
        {
          x,
          y: FLOOR + 40 - hump(way) * 16,
          size: 0.62,
          value: "0.5",
          valueSize: 27,
          look: [walks ? Math.sign(to.x - from.x) : 0, walks ? 0 : -0.8],
          hand: { x: 40, y: -58 + wave, reach: waves },
          curious: false,
        },
        time,
        pointer,
      );
    };
  },
};

export default scene;
