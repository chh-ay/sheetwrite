// A filter is a doorman. Only numbers above 5 may stay on the carpet; the others wait behind
// the hedge with their row numbers, and nobody is deleted.
import { Creature, GREEN, INK } from "../creature.js";
import { between, hump, mix, smooth } from "../motion.js";
import { band, CARD, MARGIN, sign, stars, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const ROUND = 11;
const GUESTS = [
  { value: 3, row: 2, skin: "#ff8fa8" },
  { value: 12, row: 3, skin: "#8fe36a" },
  { value: 1, row: 4, skin: "#ffc93c" },
  { value: 7, row: 5, skin: "#58c4dc" },
] as const;
const FLOOR = 158;
const PLACE = [-14, 54, 122, 190] as const;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 6.2,
  build(stage) {
    band(stage, paint("#ffd9a8", "#1d1836"));
    stars(stage, 24, 12, 80);
    stage.add("path", { d: "M248 162V26H430V162Z", fill: paint("#7a3b69", "#2b1536") });
    stage.add("path", {
      d: "M286 162V76Q322 44 358 76V162Z",
      fill: paint("#ffe9a8", "#ffd873"),
      stroke: INK,
      "stroke-width": 4,
    });
    band(stage, paint("#b9764b", "#120e24"), FLOOR - 4, 60);
    stage.add("path", { d: "M-44 154H330L350 168H-60Z", fill: "#d8315b" });
    const guests = GUESTS.map((_, index) => new Creature(stage, 101 + index));
    const rows = GUESTS.map(({ row }) =>
      words(stage, 0, 0, String(row), 17, paint("#5a2c16", "#e5d4ff")),
    );
    stage.add("path", {
      d: "M-70 204V188Q-58 176 -46 186Q-34 172 -20 184Q-6 172 8 184Q22 172 36 184Q50 172 64 184Q78 172 92 184Q106 172 120 184Q134 172 148 184Q162 172 176 184Q190 172 204 186Q220 176 230 188V204Z",
      fill: paint("#4d9a57", "#17402f"),
    });
    const doorman = new Creature(stage, 111);
    const glasses = stage.add("path", {
      d: "M-24 -4H24M-20 -4Q-20 9 -11 9T-3 -4M3 -4Q3 9 12 9T20 -4",
      fill: INK,
      stroke: INK,
      "stroke-width": 3.5,
    });
    const plate = sign(stage, { x: 322, y: 30, width: 76, text: "> 5", size: 21 });

    return (time, pointer) => {
      const t = time % ROUND;
      const is_on = t > 1 && t < 9;
      for (const [index, guest] of guests.entries()) {
        const { value, skin } = GUESTS[index] ?? GUESTS[0];
        const stays = value > 5;
        const asked = 1 + index * 0.75;
        const left = stays
          ? 0
          : smooth(between(t, asked + 0.35, asked + 0.95)) *
            (1 - smooth(between(t, 9 + index * 0.1, 9.6 + index * 0.1)));
        // The rows that stay move together.
        const kept = GUESTS.filter(({ value: v }, other) => v > 5 && other > index).length;
        const together = smooth(between(t, 4.6, 5.4)) * (1 - smooth(between(t, 8.8, 9.4)));
        const home = PLACE[index] ?? 0;
        const x = stays ? mix(home, 190 - kept * 68, together) : home;
        const peeks = left === 1 ? Math.max(0, Math.sin(time * 1.4 + index * 2)) * 9 : 0;
        const joy = stays ? hump(between(t, 5.6, 6)) + hump(between(t, 6.1, 6.5)) : 0;
        const y = FLOOR + 2 + left * 56 - peeks - hump(left) * 30 - joy * 14;
        guest.draw(
          {
            x,
            y,
            size: 0.84,
            skin,
            value: String(value),
            look: t < 4.6 && is_on ? [1, 0] : [0, left > 0.5 ? -0.8 : 0],
            curious: t > 6 || left > 0.8,
            squash: hump(between(t, asked, asked + 0.3)) * 0.12,
            hand: { x: 34, y: -60, turn: 20, reach: joy > 0.05 ? 1 : 0 },
          },
          time,
          pointer,
        );
        rows[index]?.set({
          x,
          y: Math.min(y - 60, FLOOR + 60) - hump(left) * 4,
          opacity: left > 0.9 ? 0 : 1,
        });
      }
      const now = Math.floor((t - 1) / 0.75);
      const is_checking = t > 1 && now < GUESTS.length;
      const points = is_checking ? hump(between((t - 1) % 0.75, 0, 0.6)) : 0;
      const nod =
        GUESTS[now] !== undefined && is_checking && (GUESTS[now]?.value ?? 0) > 5 ? points * 5 : 0;
      const x = 270;
      const y = FLOOR + 14 + nod;
      doorman.draw(
        {
          x,
          y,
          size: 1.05,
          height: 78,
          skin: GREEN,
          look: [is_checking ? -1 : 0, 0],
          hand: { x: -46, y: -18 - points * 14, turn: -points * 40, reach: is_checking ? 1 : 0 },
        },
        time,
      );
      glasses.set({ transform: `translate(${x - (is_checking ? 5 : 0)} ${y - 54}) scale(1.16)` });
      plate.text.set({ opacity: is_on ? 1 : 0.2 });
    };
  },
};

export default scene;
