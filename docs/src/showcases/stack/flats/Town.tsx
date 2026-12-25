/** @jsxImportSource react */
import { useEffect, useMemo, useRef, useState } from "react";

import { districts, type Flat, flats, type Place, riverAt, TOWN } from "./rentals.js";

/** Up to so many flats show their rents. */
const FEW = 46;
/** The room a rent takes, and the closest that the map comes. */
const TAG = { width: 54, height: 21, above: 9 };
const CLOSEST = 4;
/** How much of the town around the flats stays in sight. */
const AROUND = 55;

/** Rents and their colours. */
const LEVELS = [
  { name: "low", below: 1400, text: "under $1,400" },
  { name: "middle", below: 2100, text: "to $2,100" },
  { name: "high", below: Infinity, text: "more" },
];
const level = (rent: number) => LEVELS.find(({ below }) => rent < below)?.name ?? "high";
const dollars = (rent: number) => `$${rent.toLocaleString("en-US")}`;

// The town goes on beyond the flats, so that a map of any shape is full.
const river = Array.from({ length: 80 }, (_, i) => i * 20 - 350)
  .map((x, i) => `${i === 0 ? "M" : "L"}${x} ${riverAt(x).toFixed(1)}`)
  .join("");
const parks = [
  [5, 1],
  [8, 1],
  [12, 1],
  [4, 2],
  [15, 3],
  [8, 5],
  [5, 6],
  [1, 7],
  [9, 12],
  [1, 15],
  [15, 16],
  [1, 14],
  [17, 17],
  [-3, 4],
  [21, 9],
  [-5, 12],
  [23, 2],
] as const;
const bridges = [190, 450, 730];

/** Where the map stands: a place of the town times `scale`, plus `x` and `y`, is a place on the screen. */
interface View extends Place {
  readonly scale: number;
}

function view_of(size: { width: number; height: number }, shown: readonly Flat[]): View {
  const xs = shown.map(({ x }) => x);
  const ys = shown.map(({ y }) => y);
  const [left, right, top, bottom] =
    shown.length === 0
      ? [0, TOWN.width, 0, TOWN.height]
      : [
          Math.min(...xs) - AROUND,
          Math.max(...xs) + AROUND,
          Math.min(...ys) - AROUND,
          Math.max(...ys) + AROUND,
        ];
  const whole = Math.min(size.width / TOWN.width, size.height / TOWN.height);
  const scale = Math.min(
    size.width / (right - left),
    size.height / (bottom - top),
    whole * CLOSEST,
  );
  return {
    scale,
    x: size.width / 2 - ((left + right) / 2) * scale,
    y: size.height / 2 - ((top + bottom) / 2) * scale,
  };
}

/** The flats whose rents have room, so that none lies over another one. The selected one comes first. */
function tags(shown: readonly Flat[], view: View, selected: number | undefined) {
  const placed: Place[] = [];
  const order = [...shown].sort(
    (a, b) => Number(b.number === selected) - Number(a.number === selected) || a.y - b.y,
  );
  return order.flatMap((flat) => {
    const x = flat.x * view.scale + view.x;
    const y = flat.y * view.scale + view.y;
    const spots = [y - TAG.above - TAG.height, y + TAG.above];
    const top = spots.find((spot) =>
      placed.every((other) => {
        const is_beside = Math.abs(other.x - x) >= TAG.width + 2;
        return is_beside || Math.abs(other.y - spot) >= TAG.height + 2;
      }),
    );
    if (top === undefined) return [];
    placed.push({ x, y: top });
    return [{ number: flat.number, x, y: top }];
  });
}

/** The flats of the sheet on a map of their town, each in the colour of its rent. */
export function Town(props: {
  rents: ReadonlyMap<number, number>;
  district: string | undefined;
  selected: number | undefined;
  onChoose: (district: string) => void;
  onSelect: (flat: number) => void;
}) {
  const { rents, district, selected, onChoose, onSelect } = props;
  const map = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });
  useEffect(() => {
    const observer = new ResizeObserver(([entry]) => {
      if (entry) setSize({ width: entry.contentRect.width, height: entry.contentRect.height });
    });
    if (map.current) observer.observe(map.current);
    return () => observer.disconnect();
  }, []);

  const shown = useMemo(() => flats.filter(({ number }) => rents.has(number)), [rents]);
  const is_few = shown.length <= FEW;
  const is_near = is_few || district !== undefined;
  const view = view_of(size, is_near ? shown : []);
  const least = Math.min(...rents.values());

  return (
    <div className="town" ref={map}>
      {size.width > 0 && (
        <svg aria-hidden="true">
          <defs>
            <pattern
              height={38}
              id="town-blocks"
              patternUnits="userSpaceOnUse"
              width={46}
              x={8}
              y={8}
            >
              <rect className="town__block" height={32} width={40} />
            </pattern>
          </defs>
          <g
            className="town__ground"
            style={{ transform: `translate(${view.x}px, ${view.y}px) scale(${view.scale})` }}
          >
            <rect fill="url(#town-blocks)" height={2000} width={2300} x={-700} y={-670} />
            {parks.map(([col, row]) => (
              <rect
                className="town__park"
                height={32}
                key={`${col} ${row}`}
                width={40}
                x={8 + col * 46}
                y={8 + row * 38}
              />
            ))}
            <path className="town__bank" d={river} />
            <path className="town__river" d={river} />
            {bridges.map((x) => (
              <rect
                className="town__bridge"
                height={68}
                key={x}
                width={14}
                x={x - 7}
                y={riverAt(x) - 34}
              />
            ))}
            {flats.map(({ number, x, y }) => (
              <circle
                cx={x}
                cy={y}
                data-gone={!rents.has(number) || undefined}
                data-level={level(rents.get(number) ?? 0)}
                data-selected={number === selected || undefined}
                key={number}
                onClick={() => onSelect(number)}
                r={(number === selected ? 9 : is_near ? 6.5 : 4.5) / view.scale}
              />
            ))}
          </g>
        </svg>
      )}
      {is_few &&
        tags(shown, view, selected).map(({ number, x, y }) => (
          <span
            className="town__rent"
            key={number}
            style={{ left: x - TAG.width / 2, top: y, width: TAG.width, height: TAG.height }}
          >
            {dollars(rents.get(number) ?? 0)}
          </span>
        ))}
      {districts
        .filter(({ name }) => (district === undefined ? !is_near : name === district))
        .map(({ name, x, y, radius }) => (
          <button
            aria-pressed={name === district}
            key={name}
            onClick={() => onChoose(name)}
            style={
              name === district
                ? { left: "50%", top: 12 }
                : { left: x * view.scale + view.x, top: (y - radius - 34) * view.scale + view.y }
            }
            type="button"
          >
            {name}
            {name === district && " ×"}
          </button>
        ))}
      <p>
        <b>{rents.size.toLocaleString("en-US")}</b> {rents.size === 1 ? "flat" : "flats"}
        {rents.size > 0 && (
          <>
            , from <b>{dollars(least)}</b>
          </>
        )}
      </p>
      <ul>
        {LEVELS.map(({ name, text }) => (
          <li data-level={name} key={name}>
            {text}
          </li>
        ))}
      </ul>
    </div>
  );
}
