// Files arrive like suitcases. The scanner looks inside: what is good becomes a sheet, and a
// file that would blow up stops at the gate.
import { Creature, INK } from "../creature.js";
import { between, hump, quiver, smooth } from "../motion.js";
import { band, CARD, MARGIN, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const ROUND = 12;
const EACH = 4;
const BELT = 150;
const CASES = [
  { name: "XLSX", fill: "#2fa866", isBad: false },
  { name: "CSV", fill: "#ffc93c", isBad: false },
  { name: "XLSX", fill: "#b4545f", isBad: true },
] as const;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 1.9,
  build(stage) {
    band(stage, paint("#d6e6fb", "#151b36"));
    stage.add("path", {
      d: "M-52 16H96V84H-52Z",
      fill: paint("#9bd0ff", "#26346b"),
      stroke: paint("#ffffff", "#3d4d8c"),
      "stroke-width": 6,
    });
    const plane = stage.add("path", {
      d: "M-30 0Q-24 -9 8 -8L-4 -24H4L20 -8H30Q38 -4 30 0L12 3L2 16H-6L2 3H-22Z",
      fill: "#ffffff",
    });
    band(stage, paint("#7f93b8", "#0c1024"), BELT + 26, 40);
    stage.add("rect", {
      x: -80,
      y: BELT,
      width: 330,
      height: 20,
      rx: 10,
      fill: "#39435a",
      stroke: INK,
      "stroke-width": 4,
    });
    const wheels = Array.from({ length: 9 }, () =>
      stage.add("path", { d: "M-5 0H5M0 -5V5", stroke: "#9aa7c0", "stroke-width": 3 }),
    );
    const cases = CASES.map(({ name, fill, isBad: is_bad }) => {
      const all = stage.add("g");
      all.add("path", { d: "M-11 -44V-53H11V-44", fill: "none", stroke: INK, "stroke-width": 5 });
      all.add("rect", {
        x: -34,
        y: -45,
        width: 68,
        height: 45,
        fill,
        stroke: INK,
        "stroke-width": 4,
      });
      const label = words(all, 0, -16, name, 18, is_bad ? "#ffffff" : INK);
      const inside = all.add("g", { opacity: 0 });
      inside.add("rect", { x: -32, y: -43, width: 64, height: 41, fill: "#0d2b2b" });
      if (is_bad) {
        inside.add("circle", { cx: -2, cy: -18, r: 13, fill: "#ff5a4a" });
        inside.add("path", {
          d: "M6 -28Q12 -40 21 -34",
          stroke: "#ffc93c",
          "stroke-width": 4,
          fill: "none",
        });
      } else {
        for (let cell = 0; cell < 6; cell++)
          inside.add("rect", {
            x: -24 + (cell % 3) * 17,
            y: -36 + Math.floor(cell / 3) * 16,
            width: 13,
            height: 12,
            fill: "#3edc9b",
          });
      }
      return { all, label, inside };
    });
    stage.add("path", {
      d: "M118 152V48H222V152H206V78H134V152Z",
      fill: paint("#ffffff", "#53608f"),
      stroke: INK,
      "stroke-width": 5,
      "stroke-linejoin": "round",
    });
    const light = stage.add("circle", { cx: 170, cy: 62, r: 8, stroke: INK, "stroke-width": 3.5 });
    const beam = stage.add("rect", { x: 134, y: 79, width: 72, height: 71, fill: "#7dffd0" });
    const sheet = stage.add("g");
    sheet.add("rect", {
      x: -34,
      y: -50,
      width: 68,
      height: 50,
      fill: "#ffffff",
      stroke: INK,
      "stroke-width": 4,
    });
    sheet.add("path", {
      d: "M-34 -34H34M-34 -17H34M-12 -50V0M11 -50V0",
      stroke: INK,
      "stroke-width": 3,
    });
    const officer = new Creature(stage, 181);
    const cap = stage.add("path", {
      d: "M-32 0Q-34 -20 0 -20T32 0L40 5H-32Z",
      fill: "#2f5fd0",
      stroke: INK,
      "stroke-width": 4,
      "stroke-linejoin": "round",
    });
    const stop = stage.add("g");
    stop.add("path", {
      d: "M-14 -33H14L33 -14V14L14 33H-14L-33 14V-14Z",
      fill: "#e5342b",
      stroke: "#ffffff",
      "stroke-width": 4,
    });
    words(stop, 0, 6, "STOP", 18, "#ffffff");

    return (time, pointer) => {
      const t = time % ROUND;
      const now = Math.floor(t / EACH);
      const s = t % EACH;
      const is_bad = CASES[now]?.isBad ?? false;
      const enters = smooth(between(s, 0, 1.2));
      const scans = s > 1.2 && s < 2.2;
      const leaves = smooth(between(s, 2.3, 3));
      const x = -90 + enters * 260 + (is_bad ? -leaves * 280 : leaves * 86);
      for (const [index, { all, inside }] of cases.entries()) {
        all.set({
          opacity: index === now && (is_bad || s < 2.95) ? 1 : 0,
          transform: `translate(${x} ${BELT}) rotate(${is_bad && scans ? Math.sin(time * 40) * 2.5 : 0})`,
        });
        inside.set({ opacity: scans ? 1 : 0 });
      }
      const moves = (s < 1.2 ? enters * 260 : 260) + (is_bad ? -leaves * 280 : leaves * 86);
      for (const [index, wheel] of wheels.entries())
        wheel.set({
          transform: `translate(${-60 + index * 36} ${BELT + 10}) rotate(${moves * 4})`,
        });
      light.set({ fill: scans ? (is_bad ? "#ff3b30" : "#3edc9b") : "#8b93a8" });
      beam.set({
        opacity: scans ? 0.28 + Math.sin(time * 22) * 0.12 : 0,
        fill: is_bad ? "#ff8a80" : "#7dffd0",
      });
      const opens = between(s, 2.95, 3.3);
      sheet.set({
        opacity: !is_bad && s > 2.95 ? 1 - between(s, 3.8, 4) : 0,
        transform: `translate(250 ${BELT - hump(opens) * 30}) scale(${0.5 + smooth(opens) * 0.32})`,
      });
      const alarm = is_bad && s > 1.3 && s < 3.3 ? 1 : 0;
      const hop = !is_bad ? hump(between(s, 3.1, 3.5)) : quiver(between(s, 1.3, 2)) * 0.4;
      const y = BELT + 34 - hop * 16;
      officer.draw(
        {
          x: 326,
          y,
          size: 1.1,
          look: [s < 3 ? -1 : 0, 0],
          lid: scans && alarm === 0 ? 0.35 : 0,
          hand: { x: alarm === 1 ? -44 : 42, y: -60, reach: alarm === 1 || hop > 0.1 ? 1 : 0 },
          curious: s > 3.4,
        },
        time,
        pointer,
      );
      cap.set({ transform: `translate(326 ${y - 57}) rotate(${hop * -8})` });
      stop.set({
        opacity: alarm,
        transform: `translate(268 ${y - 96}) rotate(${Math.sin(time * 9) * 5}) scale(0.95)`,
      });
      plane.set({
        transform: `translate(${-90 + ((time * 26) % 230)} ${50 - ((time * 26) % 230) * 0.1})`,
        opacity: (time * 26) % 230 > 70 && (time * 26) % 230 < 152 ? 1 : 0,
      });
    };
  },
};

export default scene;
