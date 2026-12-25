// A tower with a million floors. Only the floors in the window have anybody in them; the
// others are empty outlines. The cell rides the scroll bar.
import { Creature, INK, WHITE } from "../creature.js";
import { between, chance, clamp, hump, mix, smooth } from "../motion.js";
import { inFineUnits, pointerInFineUnits } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const FLOOR = 62;
const VIEW = { top: 57, bottom: 243, left: 96, right: 540 };
const LAST = 1_048_576;
const ROUND = 13;
const SKINS = ["#ffc93c", "#ff8a5c", "#58c4dc", "#b69cff", "#ff7aa8", "#8fe36b"] as const;
const TRACK = { top: 48, bottom: 252, x: 640 };

/** The floor at the window's top, as the scroll bar has it. */
function top_floor(t: number): number {
  const start = 1 + smooth(between(t, 0.6, 2.2)) * 2;
  const last = LAST - 2;
  if (t < 2.6) return start;
  if (t < 6) return mix(3, last, smooth(between(t, 2.6, 5.7)) ** 1.6);
  if (t < 8.4) return last;
  return mix(last, 1, smooth(between(t, 8.4, 11.4)));
}

const scene: Scene = {
  still: 7.1,
  build(card) {
    const stage = inFineUnits(card);
    stage.add("rect", { width: 720, height: 300, fill: paint("#cfe9ff", "#101a3d") });
    const clouds = [0, 1, 2].map((index) =>
      stage.add("path", {
        d: "M0 0h96a17 17 0 0 0 -16 -17a27 27 0 0 0 -49 -6a20 20 0 0 0 -31 23Z",
        fill: paint("#ffffff", "#1c2958"),
        "data-index": index,
      }),
    );
    stage.add("rect", {
      x: VIEW.left,
      y: VIEW.top,
      width: VIEW.right - VIEW.left,
      height: VIEW.bottom - VIEW.top,
      fill: paint("#fff4dc", "#2b2560"),
    });
    const floors = [0, 1, 2, 3, 4].map((index) => {
      const room = stage.add("g");
      room.add("rect", {
        x: VIEW.left,
        width: VIEW.right - VIEW.left,
        height: 5,
        fill: paint("#e0b77a", "#4b3f96"),
      });
      const number = room.add("text", {
        class: "cell-value",
        x: VIEW.left + 168,
        "font-size": 28,
        "text-anchor": "end",
        fill: paint("#8a5a34", "#c9bfff"),
      });
      return {
        room,
        number,
        people: [0, 1, 2].map((place) => new Creature(room, index * 3 + place)),
      };
    });
    // What the window hides is covered, so a floor comes in at its edge.
    for (const [y, height] of [
      [0, VIEW.top],
      [VIEW.bottom, 300 - VIEW.bottom],
    ] as const) {
      stage.add("rect", {
        x: VIEW.left - 4,
        y,
        width: VIEW.right - VIEW.left + 8,
        height,
        fill: paint("#cfe9ff", "#101a3d"),
      });
    }
    const empty_floors = stage.add("path", {
      fill: "none",
      stroke: paint("#7fa9cc", "#4a5ca3"),
      "stroke-width": 3,
      "stroke-dasharray": "9 8",
    });
    stage.add("rect", {
      x: VIEW.left,
      y: VIEW.top,
      width: VIEW.right - VIEW.left,
      height: VIEW.bottom - VIEW.top,
      fill: "none",
      stroke: paint(INK, "#e8e4ff"),
      "stroke-width": 7,
    });
    stage.add("rect", {
      x: TRACK.x - 7,
      y: TRACK.top - 34,
      width: 14,
      height: TRACK.bottom - TRACK.top + 60,
      rx: 7,
      fill: paint("#9cc6e8", "#2c3a78"),
    });
    const speed_lines = [0, 1, 2, 3].map(() =>
      stage.add("line", {
        stroke: paint(WHITE, "#8fa4ff"),
        "stroke-width": 4,
        "stroke-linecap": "round",
      }),
    );
    const rider = new Creature(stage, 21);

    let drawn = 0;

    return (time, card_pointer) => {
      const pointer = pointerInFineUnits(card_pointer);
      const t = time % ROUND;
      const top = top_floor(t);
      const speed = top_floor(Math.min(t + 0.04, ROUND - 0.01)) - top;
      const rush = clamp(Math.log10(1 + Math.abs(speed)) / 4);
      const first = Math.floor(top);
      // Past a few floors a frame the eye sees no single one, so they pass at a steady pace.
      const share = Math.abs(speed) > 0.5 ? (time * 7 * Math.sign(speed) + 700) % 1 : top - first;

      for (const [index, cloud] of clouds.entries()) {
        const way = (chance(index) * 360 + time * 4 - (top / LAST) * 900 + 3600) % 360;
        cloud.set({ transform: `translate(${[-16, 574, 660][index] ?? 0} ${way - 20})` });
      }
      for (const [index, { room, number, people }] of floors.entries()) {
        const y = VIEW.top + (index - share) * FLOOR;
        const floor = first + index;
        const is_seen = y < VIEW.bottom && y + FLOOR > VIEW.top && floor <= LAST + 1;
        room.set({ opacity: is_seen ? 1 : 0, transform: `translate(0 ${y})` });
        if (!is_seen) continue;

        number.setText(floor > LAST ? "" : floor.toLocaleString("en-US"));
        number.set({ y: FLOOR / 2 + 11 });
        // Somebody moves in as the floor enters the window, and is gone as it leaves.
        const is_slow = rush < 0.15;
        const inside = is_slow
          ? clamp(Math.min(y + FLOOR - VIEW.top, VIEW.bottom - y) / (FLOOR * 0.75))
          : 1;
        // One floor of faces in each frame is enough, but nobody may move in by jerks.
        const is_moving_in = is_slow && inside < 1 && speed !== 0;
        if (drawn > 0 && drawn % floors.length !== index && !is_moving_in) continue;

        for (const [place, person] of people.entries()) {
          const seed = chance(floor * 3 + place);
          person.draw(
            {
              x: 322 + place * 82,
              y: FLOOR - 1,
              size: 0.72 * Math.max(0.01, smooth(inside)),
              skin: SKINS[Math.floor(seed * SKINS.length)] ?? "#ffc93c",
              opacity: floor > LAST ? 0 : 1,
              look: rush > 0.15 ? [0, -Math.sign(speed)] : [seed > 0.5 ? 0.8 : -0.8, 0],
              squash: rush * 0.12 * Math.sin(time * 30 + place),
              open: rush < 0.05 && seed > 0.72 ? 0 : 1,
              curious: rush < 0.05,
            },
            time + seed * 9,
            pointer === null ? null : { x: pointer.x, y: pointer.y - y },
          );
        }
      }
      drawn += 1;

      // The rest of the tower, above and below the window, as far as it goes.
      const edge_of = (floor: number): number => VIEW.top + (floor - first - share) * FLOOR;
      const roof = Math.max(-8, edge_of(1));
      const ground = Math.min(308, edge_of(LAST + 1));
      let outline = "";
      for (const x of [VIEW.left + 6, VIEW.left + 182, VIEW.right - 6]) {
        if (roof < VIEW.top) outline += `M${x} ${VIEW.top}V${roof}`;
        if (ground > VIEW.bottom) outline += `M${x} ${VIEW.bottom}V${ground}`;
      }
      for (let floor = first - 1; floor <= first + 6; floor++) {
        const y = edge_of(floor);
        const is_outside = y < VIEW.top - 4 || y > VIEW.bottom + 4;
        if (is_outside && y >= roof - 1 && y <= ground + 1)
          outline += `M${VIEW.left + 6} ${y}H${VIEW.right - 6}`;
      }
      empty_floors.set({ d: outline });

      const place = (top - 1) / (LAST - 3);
      const y = mix(TRACK.top + 22, TRACK.bottom + 22, clamp(place));
      for (const [index, line] of speed_lines.entries()) {
        const x = TRACK.x - 30 + index * 20;
        const back = -Math.sign(speed);
        const near = back > 0 ? y + 8 : y - 52;
        line.set({
          opacity: rush > 0.45 ? 1 : 0,
          x1: x,
          x2: x,
          y1: near,
          y2: near + back * (14 + chance(index + Math.floor(time * 12)) * 26),
        });
      }
      const pulls = hump(between(t, 0.3, 0.9)) + hump(between(t, 2.3, 2.9));
      rider.draw(
        {
          x: TRACK.x,
          y,
          size: 0.98,
          squash: -rush * 0.2 + pulls * 0.14,
          turn: Math.sin(time * 34) * rush * 4,
          look: rush > 0.1 ? [-0.3, Math.sign(speed)] : [-0.95, place > 0.5 ? -0.3 : 0.3],
          hand: {
            x: 0,
            y: speed < 0 ? -64 : 14,
            reach: Math.max(rush > 0.1 ? 1 : 0, Math.min(1, pulls)),
          },
          open: 1,
          curious: rush < 0.05 && t > 6.8,
        },
        time,
        pointer,
      );
    };
  },
};

export default scene;
