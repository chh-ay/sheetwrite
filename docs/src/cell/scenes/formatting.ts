// A number in the theater: bold makes it fat, italic makes it lean, underline carries it,
// and strikethrough only just misses.
import { Creature } from "../creature.js";
import { between, chance, hump, mix, quiver, slowDown, smooth, spring } from "../motion.js";
import { paint, type Scene } from "../stage.js";

const FLOOR = 168;
const ACT = 2.3;
const LETTERS = ["B", "I", "U", "S"] as const;
const CURTAIN = paint("#c9184a", "#7a0f3a");
const FOLD = paint("#a30f3d", "#5a0a2c");
const CONFETTI = ["#ffc93c", "#58c4dc", "#ff5a2b", "#3edc9b", "#ffffff"] as const;

const scene: Scene = {
  width: 360,
  height: 204,
  still: 1.15,
  build(stage) {
    stage.add("rect", { width: 360, height: 204, fill: paint("#5b1038", "#240618") });
    const letter = stage.add("text", {
      x: 180,
      class: "cell-letter",
      "font-size": 176,
      "text-anchor": "middle",
      fill: paint("#7d1d4e", "#3d0f2a"),
    });
    stage.add("rect", { y: FLOOR, width: 360, height: 40, fill: paint("#f0a35e", "#6b3a22") });
    stage.add("path", {
      d: "M60 204L92 168M130 204L142 168M230 204L218 168M300 204L268 168",
      stroke: paint("#d08544", "#54290f"),
      "stroke-width": 2,
    });
    const light = stage.add("path", {
      d: "M150 -10H210L278 176H82Z",
      fill: paint("#ffffff30", "#fff3c42e"),
    });
    const spot = stage.add("ellipse", { cy: 178, ry: 13, fill: paint("#ffd9a8", "#a8683c") });
    const line = stage.add("rect", { height: 9, rx: 4.5, fill: paint("#ffffff", "#ffe9c9") });
    const cell = new Creature(stage, 4);
    const strike = stage.add("rect", { height: 9, rx: 4.5, fill: paint("#ffffff", "#ffe9c9") });
    const papers = Array.from({ length: 34 }, (_, index) =>
      stage.add("rect", {
        width: 6,
        height: 9,
        fill: CONFETTI[index % CONFETTI.length] ?? "#ffffff",
      }),
    );
    for (const side of [0, 1]) {
      const curtain = stage.add("g", {
        transform: side === 0 ? "" : "translate(360 0) scale(-1 1)",
      });
      curtain.add("path", { d: "M0 0H70Q52 80 34 120Q46 160 42 190H0Z", fill: CURTAIN });
      curtain.add("path", {
        d: "M14 0Q18 100 12 190H20Q26 100 24 0ZM40 0Q34 90 27 124Q33 160 31 190H37Q40 156 32 122Q42 80 50 0Z",
        fill: FOLD,
      });
    }
    stage.add("path", {
      d: "M0 0H360V20Q330 40 300 20Q270 40 240 20Q210 40 180 20Q150 40 120 20Q90 40 60 20Q30 40 0 20Z",
      fill: CURTAIN,
      stroke: FOLD,
      "stroke-width": 3,
    });

    return (time, pointer) => {
      const t = time % (ACT * 4 + 1.6);
      const act = Math.min(3, Math.floor(t / ACT));
      const now = t - act * ACT;
      const in_act = (number: number): number => (act === number ? now : -1);

      const bold = in_act(0);
      const fat = spring(between(bold, 0.45, 1.1)) * (1 - smooth(between(bold, 1.85, 2.15)));
      const italic = in_act(1);
      const leaning = spring(between(italic, 0.3, 0.9)) * (1 - smooth(between(italic, 1.8, 2.1)));
      const under = in_act(2);
      const lift = smooth(between(under, 0.55, 0.85)) * (1 - smooth(between(under, 1.75, 2)));
      const struck = in_act(3);
      const duck = smooth(between(struck, 0.5, 0.68)) * (1 - spring(between(struck, 1.3, 1.8)));
      const bow = hump(between(struck, 2.1, 2.9));

      const shake = quiver(between(bold, 0.6, 1.6)) * 3;
      letter.setText(LETTERS[act] ?? "");
      const entry = spring(between(now, 0.05, 0.6));
      letter.set({
        y: 162 + shake,
        transform: act === 1 ? `translate(${30 * leaning} 0) skewX(${-12 * leaning})` : "",
        opacity: Math.min(1, entry * 1.4),
      });

      const board = mix(-140, 122, slowDown(between(under, 0.2, 0.65)));
      line.set({
        x: board + smooth(between(under, 1.8, 2.25)) * 280,
        width: 116,
        y: FLOOR - 4 - lift * 26 + Math.sin(time * 7) * lift * 2,
        opacity: act === 2 ? 1 : 0,
      });
      strike.set({
        x: mix(370, -330, between(struck, 0.35, 1.5)),
        width: 300,
        y: FLOOR - 43,
        opacity: act === 3 && now < 1.6 ? 1 : 0,
      });
      for (const [index, paper] of papers.entries()) {
        const way = between(struck, 2 + chance(index) * 0.5, 3.8 + chance(index + 9));
        paper.set({
          opacity: way > 0 && way < 1 ? 1 : 0,
          transform: `translate(${50 + chance(index + 40) * 260 + Math.sin(way * 9 + index) * 14} ${way * 210 - 10}) rotate(${way * 500 + index * 40})`,
        });
      }

      const x = 180 + leaning * 14 + Math.sin(time * 5) * lift * 5;
      cell.draw(
        {
          x,
          y: FLOOR + 6 - lift * 30 + Math.sin(time * 7) * lift * 2 + shake * 0.4,
          size: 1.18,
          width: mix(72, 112, fat),
          height: mix(50, 70, fat),
          outline: mix(5, 13, fat),
          squash: duck * 0.5 + hump(between(bold, 0.2, 0.5)) * 0.2 + bow * 0.22,
          lean: leaning * 24,
          turn: Math.sin(time * 5) * lift * 5 + bow * 8,
          look:
            act === 1
              ? [leaning, -0.2]
              : act === 2
                ? [0.5, lift]
                : [struck > 1.3 && struck < 2 ? -1 : 0, 0],
          open: struck > 0.55 && struck < 1.3 ? 0 : 1,
          hand: {
            x: mix(62, 74, lift),
            y: -44 - Math.sin(time * 9) * 5,
            turn: Math.sin(time * 9) * 20,
            reach: Math.max(lift, bow, leaning * 0.8),
          },
          curious: act === 0 && fat < 0.1,
        },
        time,
        pointer,
      );
      spot.set({ cx: x, rx: 84 + fat * 26 });
      light.set({ transform: `translate(${(x - 180) * 0.6} 0)` });
    };
  },
};

export default scene;
