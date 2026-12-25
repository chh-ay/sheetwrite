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
  // Today, the start of month 0, is at the left edge; the end of month 0 is one step to the right.
  const left = width < 700 ? 56 : 64;
  const right = width < 700 ? 88 : 208;
  const low = -0.14 * high;
  const wide = width - left - right;
  const tall = height - 40;
  return {
    left,
    x: (month: number) => left + ((month + 1) / MONTHS) * wide,
    y: (cash: number) => 12 + (1 - (cash - low) / (high - low)) * tall,
    month: (x: number) => ((x - left) / wide) * MONTHS - 1,
  };
}

/** A run's cash at the end of a month, and at its start, with the money that arrives in it. */
const closing = ({ cash, today }: Outcome, run: number, month: number): number =>
  month < 0 ? today : (cash[run * MONTHS + month] ?? 0);
const opening = (outcome: Outcome, run: number, month: number): number =>
  closing(outcome, run, month - 1) + (month === outcome.arrives ? outcome.newMoney : 0);

interface Moves {
  /** The flag passes a month while it is pulled. */
  readonly onPass: (month: number) => void;
  readonly onMove: (from: number, to: number) => void;
  readonly onUndo: () => void;
}

/** 1,000 runs as lines, the share that has cash left, and the flag that brings new money. */
export function Futures(props: Moves & { outcome: Outcome; theme: unknown }) {
  const { outcome, theme, ...moves } = props;
  const host = useRef<HTMLElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const shown = useRef<{ outcome: Outcome; high: number } | null>(null);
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

  // The lines glide to the new results, then rest. New money moves at once, with its flag.
  useEffect(() => {
    const element = canvas.current;
    if (!element || size.width === 0) return;
    const to = { outcome, high: highest(outcome) * 1.02 };
    const from = shown.current ?? to;
    const isStill =
      from.outcome.arrives !== outcome.arrives ||
      from.outcome.newMoney !== outcome.newMoney ||
      matchMedia("(prefers-reduced-motion: reduce)").matches;
    const began = performance.now();
    let frame = 0;
    const step = () => {
      const part =
        isStill || from.outcome === outcome ? 1 : Math.min(1, (performance.now() - began) / 450);
      const eased = 1 - (1 - part) ** 3;
      const between = (a: number, b: number) => a + (b - a) * eased;
      const cash = from.outcome.cash.map((value, i) => between(value, outcome.cash[i] ?? 0));
      const now = { ...outcome, cash, today: between(from.outcome.today, outcome.today) };
      const high = between(from.high, to.high);
      shown.current = part < 1 ? { outcome: now, high } : to;
      paint(element, size, high, now);
      setHigh(high);
      if (part < 1) frame = requestAnimationFrame(step);
    };
    step();
    return () => cancelAnimationFrame(frame);
  }, [outcome, size, theme]);

  const at = scales(size, high || 1);

  function pick(event: PointerEvent) {
    if (event.target instanceof Element && event.target.closest(".futures-flag")) {
      setPicked(null);
      return;
    }
    const box = event.currentTarget.getBoundingClientRect();
    const [x, y] = [event.clientX - box.left, event.clientY - box.top];
    const month = at.month(x);
    const next = Math.ceil(month);
    let run = -1;
    let least = NEAR;
    if (month >= -1 && month <= LAST)
      for (let i = 0; i < RUNS; i++) {
        if (month > (outcome.ends[i] ?? 0)) continue;
        const [a, b] = [opening(outcome, i, next), closing(outcome, i, next)];
        const distance = Math.abs(at.y(b + (a - b) * (next - month)) - y);
        if (distance < least) [run, least] = [i, distance];
      }
    setPicked(run < 0 ? null : { run, month: Math.max(0, Math.round(month)) });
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
      {size.width > 0 && high > 0 && (
        <Axes arrives={outcome.arrives} at={at} high={high} size={size} />
      )}
      <canvas ref={canvas} />
      {size.width > 0 && high > 0 && (
        <>
          <Share at={at} outcome={outcome} />
          <Flag at={at} outcome={outcome} {...moves} />
          {picked && <OneRun {...picked} at={at} outcome={outcome} size={size} />}
        </>
      )}
    </section>
  );
}

type Scales = ReturnType<typeof scales>;

function Axes(props: { arrives: number; at: Scales; high: number; size: Size }) {
  const { arrives, at, high, size } = props;
  let stride = 5e5;
  while (high / stride > 4) stride *= 2;
  const amounts = Array.from({ length: Math.ceil(high / stride) }, (_, i) => i * stride);
  const every = size.width < 700 ? 6 : 3;
  const isUnderFlag = (month: number) => arrives >= 0 && Math.abs(at.x(month) - at.x(arrives)) < 28;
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
        i % every === 0 && !isUnderFlag(i) ? (
          <text key={month} textAnchor="middle" x={at.x(i - 1)} y={size.height - 9}>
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
    .filter((i) => outcome.ends[i] === MONTHS)
    .map((i) => closing(outcome, i, LAST))
    .sort((a, b) => a - b);
  const style = { left: at.x(LAST), top: at.y(rest[rest.length >> 1] ?? 0) };
  return (
    <p className="futures-share" data-low={outcome.left < 0.8 ? "" : undefined} style={style}>
      <strong>{Math.round(outcome.left * 100)}%</strong> of the runs still have cash in{" "}
      {months[LAST]}
    </p>
  );
}

/** The new money: pull it to another month, or use the arrow keys. */
function Flag(props: Moves & { at: Scales; outcome: Outcome }) {
  const { at, onMove, onPass, onUndo, outcome } = props;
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
        const isUndo = (event.metaKey || event.ctrlKey) && !event.shiftKey && event.key === "z";
        if (step === undefined && !isUndo) return;
        event.preventDefault();
        if (step === undefined) onUndo();
        else onMove(arrives, inPlan(arrives + step));
      }}
      onLostPointerCapture={() => {
        if (start.current !== null && start.current !== arrives) onMove(start.current, arrives);
        start.current = null;
      }}
      onPointerDown={(event) => {
        event.currentTarget.setPointerCapture(event.pointerId);
        start.current = arrives;
      }}
      onPointerMove={(event) => {
        const box = event.currentTarget.parentElement?.getBoundingClientRect();
        if (start.current === null || !box) return;
        const month = inPlan(at.month(event.clientX - box.left) + 1);
        if (month !== arrives) onPass(month);
      }}
      role="slider"
      style={
        {
          "--x": `${at.x(arrives - 1)}px`,
          "--push": `${Math.max(0, 80 - at.x(arrives - 1))}px`,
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
  const isOut = end < MONTHS;
  const cash = Array.from(outcome.cash.subarray(run * MONTHS, run * MONTHS + end + 1)).slice(
    0,
    MONTHS,
  );
  const points = cash.flatMap((value, m) => [
    `${at.x(m - 1)},${at.y(opening(outcome, run, m))}`,
    `${at.x(m)},${at.y(value)}`,
  ]);
  const lowest = Math.min(outcome.today, ...cash);
  const here = Math.min(month, cash.length - 1);
  const [x, y] = [at.x(here), at.y(cash[here] ?? 0)];
  return (
    <>
      <svg className="futures-run" data-out={isOut ? "" : undefined}>
        <polyline points={`${at.x(-1)},${at.y(outcome.today)} ${points.join(" ")}`} />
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
          End of {months[here]}: {money(cash[here] ?? 0)}
        </span>
        <span>
          {isOut
            ? `Out of cash in ${months[end]}`
            : `${money(cash[LAST] ?? 0)} at the end, ${lowest === cash[LAST] ? "its lowest point" : `never below ${money(lowest)}`}`}
        </span>
      </p>
    </>
  );
}

const highest = ({ cash, today }: Outcome): number =>
  cash.reduce((high, value) => Math.max(high, value), Math.max(6e5, today));

function paint(canvas: HTMLCanvasElement, size: Size, high: number, outcome: Outcome): void {
  const { width, height } = size;
  canvas.width = width * devicePixelRatio;
  canvas.height = height * devicePixelRatio;
  const context = canvas.getContext("2d");
  if (!context) return;
  const lines = LINES[document.documentElement.dataset.theme === "dark" ? "dark" : "light"];
  const at = scales(size, high);
  context.scale(devicePixelRatio, devicePixelRatio);

  // One by one, so that lines on top of each other add up. New money lifts them all in one step.
  for (const isOut of [false, true]) {
    context.strokeStyle = context.fillStyle = isOut ? lines.out : lines.good;
    for (let run = 0; run < RUNS; run++) {
      const end = outcome.ends[run] ?? 0;
      if (end < MONTHS !== isOut) continue;
      context.globalAlpha = lines.alpha;
      context.beginPath();
      context.moveTo(at.x(-1), at.y(outcome.today));
      for (let month = 0; month <= Math.min(LAST, end); month++) {
        if (month === outcome.arrives)
          context.moveTo(at.x(month - 1), at.y(opening(outcome, run, month)));
        context.lineTo(at.x(month), at.y(closing(outcome, run, month)));
      }
      context.stroke();
      if (!isOut) continue;
      context.globalAlpha = 0.7;
      context.fillRect(at.x(end) - 2, at.y(closing(outcome, run, end)) - 2, 4, 4);
    }
  }
}
