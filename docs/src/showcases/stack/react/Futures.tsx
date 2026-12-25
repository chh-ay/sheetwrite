/** @jsxImportSource react */
import { type CSSProperties, type PointerEvent, useEffect, useRef, useState } from "react";

import { MONTHS, months, type Outcome, RUNS } from "./plan.js";

const LAST = MONTHS - 1;
/** A run with cash left, and one that runs out. */
const LINES = {
  light: { good: "#0f9b63", out: "#ff5a3c", alpha: 0.13 },
  dark: { good: "#3fdd9b", out: "#ff5a3c", alpha: 0.2 },
};
/** How near to a line the pointer has to be, in pixels. */
const NEAR = 24;

const money = (value: number): string => {
  const thousands = Math.round(Math.abs(value) / 1000);
  const text = thousands >= 1000 ? `${(thousands / 1000).toFixed(2)}m` : `${thousands}k`;
  return `${value < 0 ? "−" : ""}$${text}`;
};

interface Size {
  readonly width: number;
  readonly height: number;
}

/** Where a month and an amount are on the picture. */
function scales({ width, height }: Size, high: number) {
  const left = width < 700 ? 44 : 64;
  const right = width < 700 ? 88 : 208;
  const low = -0.14 * high;
  const wide = width - left - right;
  const tall = height - 40;
  return {
    left,
    x: (month: number) => left + (month / LAST) * wide,
    y: (cash: number) => 12 + (1 - (cash - low) / (high - low)) * tall,
    month: (x: number) => ((x - left) / wide) * LAST,
  };
}

/** 1,000 runs as lines, the share that has cash left, and the flag that brings new money. */
export function Futures(props: {
  outcome: Outcome;
  onMove: (month: number, start?: number) => void;
  theme: unknown;
}) {
  const { outcome, onMove, theme } = props;
  const host = useRef<HTMLElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const shown = useRef<{ cash: Float64Array; high: number } | null>(null);
  const [size, setSize] = useState<Size>({ width: 0, height: 0 });
  const [high, setHigh] = useState(0);
  const [picked, setPicked] = useState<{ run: number; month: number } | null>(null);

  useEffect(() => {
    const element = host.current;
    if (!element) return;
    const observer = new ResizeObserver(() =>
      setSize({ width: element.clientWidth, height: element.clientHeight }),
    );
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  // The lines glide to the new results, then rest.
  useEffect(() => {
    const element = canvas.current;
    if (!element || size.width === 0) return;
    const to = { cash: outcome.cash, high: Math.max(6e5, highest(outcome) * 0.97) };
    const from = shown.current ?? to;
    const isStill = matchMedia("(prefers-reduced-motion: reduce)").matches;
    const began = performance.now();
    let frame = 0;
    const step = () => {
      const part = isStill || from === to ? 1 : Math.min(1, (performance.now() - began) / 450);
      const eased = 1 - (1 - part) ** 3;
      const cash = from.cash.map((value, i) => value + ((to.cash[i] ?? 0) - value) * eased);
      shown.current = { cash, high: from.high + (to.high - from.high) * eased };
      paint(element, size, shown.current, outcome.ends);
      setHigh(shown.current.high);
      if (part < 1) frame = requestAnimationFrame(step);
    };
    step();
    return () => cancelAnimationFrame(frame);
  }, [outcome, size, theme]);

  const at = scales(size, high || 1);

  function pick(event: PointerEvent) {
    const box = event.currentTarget.getBoundingClientRect();
    const [x, y] = [event.clientX - box.left, event.clientY - box.top];
    const month = at.month(x);
    const before = Math.floor(month);
    let run = -1;
    let least = NEAR;
    if (month >= 0 && month <= LAST)
      for (let i = 0; i < RUNS; i++) {
        if (month > (outcome.ends[i] ?? 0) - 1) continue;
        const a = outcome.cash[i * MONTHS + before] ?? 0;
        const b = outcome.cash[i * MONTHS + Math.min(LAST, before + 1)] ?? 0;
        const distance = Math.abs(at.y(a + (b - a) * (month - before)) - y);
        if (distance < least) [run, least] = [i, distance];
      }
    setPicked(run < 0 ? null : { run, month: Math.round(month) });
  }

  return (
    <section
      aria-label="Cash over 24 months, in 1,000 runs"
      className="futures"
      data-picked={picked ? "" : undefined}
      onPointerDown={pick}
      onPointerLeave={() => setPicked(null)}
      onPointerMove={pick}
      ref={host}
    >
      {size.width > 0 && high > 0 && <Axes at={at} high={high} size={size} />}
      <canvas ref={canvas} />
      {size.width > 0 && high > 0 && (
        <>
          <Share at={at} outcome={outcome} />
          <Flag at={at} onMove={onMove} outcome={outcome} />
          {picked && <OneRun {...picked} at={at} outcome={outcome} size={size} />}
        </>
      )}
    </section>
  );
}

type Scales = ReturnType<typeof scales>;

function Axes({ at, high, size }: { at: Scales; high: number; size: Size }) {
  const stride = high > 4e6 ? 2e6 : high > 2e6 ? 1e6 : 5e5;
  const amounts = Array.from({ length: Math.ceil(high / stride) }, (_, i) => i * stride);
  const every = size.width < 700 ? 6 : 3;
  return (
    <svg aria-hidden="true" className="futures-axes">
      <rect height={size.height - at.y(0)} width="100%" y={at.y(0)} />
      {amounts.map((amount) => (
        <g data-zero={amount === 0 ? "" : undefined} key={amount}>
          <line x1={at.left} x2={at.x(LAST)} y1={at.y(amount)} y2={at.y(amount)} />
          <text dy="0.33em" textAnchor="end" x={at.left - 8} y={at.y(amount)}>
            {amount === 0 ? "$0" : amount < 1e6 ? money(amount) : `$${amount / 1e6}m`}
          </text>
        </g>
      ))}
      {months.map((month, i) =>
        i % every === 0 ? (
          <text key={month} textAnchor="middle" x={at.x(i)} y={size.height - 9}>
            {month}
          </text>
        ) : null,
      )}
    </svg>
  );
}

/** Where the lines end: how many of them still have cash. */
function Share({ at, outcome }: { at: Scales; outcome: Outcome }) {
  const rest = Array.from({ length: RUNS }, (_, i) => i)
    .filter((i) => (outcome.ends[i] ?? 0) > MONTHS)
    .map((i) => outcome.cash[i * MONTHS + LAST] ?? 0)
    .sort((a, b) => a - b);
  const style = { left: at.x(LAST), top: at.y(rest[rest.length >> 1] ?? 0) };
  return (
    <p className="futures-share" data-low={outcome.left < 0.6 ? "" : undefined} style={style}>
      <strong>{Math.round(outcome.left * 100)}%</strong> of the runs still have cash in{" "}
      {months[LAST]}
    </p>
  );
}

/** The new money: pull it to another month, or use the arrow keys. */
function Flag(props: {
  at: Scales;
  onMove: (month: number, start?: number) => void;
  outcome: Outcome;
}) {
  const { at, onMove, outcome } = props;
  const { arrives, newMoney } = outcome;
  /** The month the flag was in when the pull began. */
  const start = useRef<number | null>(null);
  if (arrives < 0) return null;
  const inPlan = (month: number) => Math.max(0, Math.min(LAST, Math.round(month)));
  return (
    <div
      aria-label="New money arrives in"
      aria-valuemax={LAST}
      aria-valuemin={0}
      aria-valuenow={arrives}
      aria-valuetext={months[arrives]}
      className="futures-flag"
      onKeyDown={(event) => {
        const step = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
        if (step === undefined) return;
        event.preventDefault();
        onMove(inPlan(arrives + step), arrives);
      }}
      onLostPointerCapture={() => {
        if (start.current !== null && start.current !== arrives) onMove(arrives, start.current);
        start.current = null;
      }}
      onPointerDown={(event) => {
        event.currentTarget.setPointerCapture(event.pointerId);
        start.current = arrives;
      }}
      onPointerMove={(event) => {
        event.stopPropagation();
        const box = event.currentTarget.parentElement?.getBoundingClientRect();
        if (start.current === null || !box) return;
        const month = inPlan(at.month(event.clientX - box.left));
        if (month !== arrives) onMove(month);
      }}
      role="slider"
      style={
        {
          "--x": `${at.x(arrives)}px`,
          "--push": `${Math.max(0, 80 - at.x(arrives))}px`,
        } as CSSProperties
      }
      tabIndex={0}
    >
      <span>
        +{money(newMoney)} <small>{months[arrives]}</small>
      </span>
    </div>
  );
}

/** One line lifted out of the others, and what happened in that run. */
function OneRun(props: { at: Scales; month: number; outcome: Outcome; run: number; size: Size }) {
  const { at, month, outcome, run, size } = props;
  const end = outcome.ends[run] ?? 0;
  const isOut = end <= MONTHS;
  const cash = Array.from(
    outcome.cash.subarray(run * MONTHS, run * MONTHS + (isOut ? end : MONTHS)),
  );
  const lowest = cash.indexOf(Math.min(...cash));
  const here = Math.min(month, cash.length - 1);
  const [x, y] = [at.x(here), at.y(cash[here] ?? 0)];
  return (
    <>
      <svg className="futures-run" data-out={isOut ? "" : undefined}>
        <polyline points={cash.map((value, m) => `${at.x(m)},${at.y(value)}`).join(" ")} />
        <circle cx={x} cy={y} r="4" />
      </svg>
      <p
        className="futures-note"
        style={{
          top: Math.max(y, 84),
          [x < size.width / 2 ? "left" : "right"]: x < size.width / 2 ? x : size.width - x,
        }}
      >
        <strong>Run {run + 1}</strong>
        <span>
          {months[here]}: {money(cash[here] ?? 0)}
        </span>
        <span>
          {isOut
            ? `Out of cash in ${months[end - 1]}`
            : `${money(cash[LAST] ?? 0)} at the end, ${lowest === LAST ? "its lowest point" : `never below ${money(cash[lowest] ?? 0)}`}`}
        </span>
      </p>
    </>
  );
}

const highest = ({ cash }: Outcome): number =>
  cash.reduce((high, value) => Math.max(high, value), 0);

function paint(
  canvas: HTMLCanvasElement,
  size: Size,
  { cash, high }: { cash: Float64Array; high: number },
  ends: Float64Array,
): void {
  const { width, height } = size;
  canvas.width = width * devicePixelRatio;
  canvas.height = height * devicePixelRatio;
  const context = canvas.getContext("2d");
  if (!context) return;
  const lines = LINES[document.documentElement.dataset.theme === "dark" ? "dark" : "light"];
  const at = scales(size, high);
  context.scale(devicePixelRatio, devicePixelRatio);

  // One by one, so that lines on top of each other add up.
  for (const isOut of [false, true]) {
    context.strokeStyle = isOut ? lines.out : lines.good;
    for (let run = 0; run < RUNS; run++) {
      const end = ends[run] ?? 0;
      if (end <= MONTHS !== isOut) continue;
      context.globalAlpha = lines.alpha;
      context.beginPath();
      for (let month = 0; month < Math.min(MONTHS, end); month++)
        context.lineTo(at.x(month), at.y(cash[run * MONTHS + month] ?? 0));
      context.stroke();
      if (!isOut) continue;
      context.globalAlpha = 0.7;
      context.fillStyle = context.strokeStyle;
      context.fillRect(at.x(end - 1) - 2, at.y(cash[run * MONTHS + end - 1] ?? 0) - 2, 4, 4);
    }
  }
}
