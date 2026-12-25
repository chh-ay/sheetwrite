/** @jsxImportSource react */
import { type KeyboardEvent, type PointerEvent, useEffect, useRef } from "react";

import { dateOf, dateText, DAY, DAYS, MINUTES, weatherAt } from "./minutes.js";

/** Half hours of a day: the rows of the picture. */
const HALVES = 48;
const HALF = DAY / HALVES;

/** Temperatures and their colours; between two of them, the colours mix. */
const SCALE: readonly (readonly [temperature: number, red: number, green: number, blue: number])[] =
  [
    [-8, 38, 58, 140],
    [0, 84, 140, 235],
    [7, 150, 208, 236],
    [13, 250, 240, 196],
    [19, 255, 200, 74],
    [26, 250, 122, 66],
    [33, 196, 32, 40],
  ];

function color(temperature: number): readonly [number, number, number] {
  const above = SCALE.findIndex(([at]) => temperature <= at);
  const [to, ...end] = SCALE.at(above) ?? [0, 0, 0, 0];
  const [from, ...start] = SCALE.at(Math.max(0, above < 0 ? above : above - 1)) ?? [0, 0, 0, 0];
  const part = to === from ? 1 : Math.max(0, (temperature - from) / (to - from));
  const mix = (a: number, b: number) => a + (b - a) * part;
  return [mix(start[0], end[0]), mix(start[1], end[1]), mix(start[2], end[2])];
}

/** Each day a column, each half hour a row; without the sun a colour is darker. */
function paint(canvas: HTMLCanvasElement): void {
  const context = canvas.getContext("2d");
  if (context === null) return;
  const image = context.createImageData(DAYS, HALVES);
  for (let day = 0; day < DAYS; day++) {
    for (let half = 0; half < HALVES; half++) {
      const { temperature, sun } = weatherAt(day * DAY + half * HALF);
      const light = 0.72 + Math.min(1, sun * 1.6) * 0.28;
      const [red, green, blue] = color(temperature);
      image.data.set([red * light, green * light, blue * light, 255], (half * DAYS + day) * 4);
    }
  }
  context.putImageData(image, 0, 0);
}

const months = Array.from({ length: DAYS }, (_, day) => ({ day, date: dateOf(day * DAY) }))
  .filter(({ date }) => date.getUTCDate() === 1)
  .map(({ day, date }) => ({
    day,
    isQuarter: date.getUTCMonth() % 6 === 0,
    name:
      date.toLocaleString("en-US", { month: "short", timeZone: "UTC" }) +
      (date.getUTCMonth() === 0 ? ` ${date.getUTCFullYear()}` : ""),
  }));

const KEYS: Readonly<Record<string, number>> = {
  ArrowLeft: -DAY,
  ArrowRight: DAY,
  ArrowUp: -HALF,
  ArrowDown: HALF,
  PageUp: -30 * DAY,
  PageDown: 30 * DAY,
  Home: -MINUTES,
  End: MINUTES,
};

const inside = (minute: number) => Math.max(0, Math.min(MINUTES - 1, minute));

/** The whole time as one picture of its temperatures: days across, hours down. */
export function Years(props: { minute: number; onChoose: (minute: number) => void }) {
  const { minute, onChoose } = props;
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    if (canvas.current) paint(canvas.current);
  }, []);

  function point(event: PointerEvent<HTMLDivElement>) {
    if (event.type === "pointermove" && !event.currentTarget.hasPointerCapture(event.pointerId)) {
      return;
    }
    const box = event.currentTarget.getBoundingClientRect();
    const day = Math.floor(((event.clientX - box.left) / box.width) * DAYS);
    const half = Math.floor(((event.clientY - box.top) / box.height) * HALVES);
    const at = Math.max(0, Math.min(HALVES - 1, half)) * HALF;
    onChoose(inside(Math.max(0, Math.min(DAYS - 1, day)) * DAY + at));
  }

  function press(event: KeyboardEvent) {
    const step = KEYS[event.key];
    if (step === undefined) return;
    event.preventDefault();
    onChoose(inside(minute + step));
  }

  return (
    <div className="years">
      <div
        aria-label="Day and time"
        aria-valuemax={MINUTES}
        aria-valuemin={1}
        aria-valuenow={minute + 1}
        aria-valuetext={dateText(minute)}
        className="years__picture"
        onKeyDown={press}
        onPointerDown={(event) => {
          event.currentTarget.setPointerCapture(event.pointerId);
          point(event);
        }}
        onPointerMove={point}
        role="slider"
        tabIndex={0}
      >
        <canvas height={HALVES} ref={canvas} width={DAYS} />
        <i style={{ left: `${(minute / DAY / DAYS) * 100}%` }}>
          <b style={{ top: `${((minute % DAY) / DAY) * 100}%` }} />
        </i>
      </div>
      <div aria-hidden="true" className="years__months">
        {months.map(({ day, name, isQuarter }) => (
          <span
            data-quarter={isQuarter || undefined}
            key={day}
            style={{ left: `${(day / DAYS) * 100}%` }}
          >
            {name}
          </span>
        ))}
      </div>
    </div>
  );
}
