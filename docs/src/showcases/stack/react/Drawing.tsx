/** @jsxImportSource react */
import { type PointerEvent, useRef } from "react";

const FLOOR = 236;
const MOST = { width: 200, height: 220 };
const LEAST = { width: 60, height: 60 };
const STEP = 10;
const WALL = "light-dark(#e3edff, #1b2140)";
const GROUND = "light-dark(#b9cbf2, #10142a)";
const WOOD = "light-dark(#8a4f1d, #c98a4b)";
const COLORS = ["#ff6b4a", "#ffc93c", "#58c4dc", "#8fe36a", "#ff8fa8", "#7f8cff"] as const;

const within = (value: number, axis: "width" | "height"): number =>
  Math.min(MOST[axis], Math.max(LEAST[axis], Math.round(value / STEP) * STEP));

/** The same number between 0 and 1 for the same seed. */
function chance(seed: number): number {
  const value = Math.sin(seed * 127.1 + 311.7) * 43_758.5453;
  return value - Math.floor(value);
}

/** What stands on one board: books, and now and then a plant. */
function Things({ board, width, room }: { board: number; width: number; room: number }) {
  const things = [];
  let x = 6;
  for (let index = 0; ; index++) {
    const luck = chance(board * 31 + index);
    const is_plant = luck > 0.93;
    const wide = is_plant ? 17 : 5 + luck * 6;
    if (x + wide > width - 6) break;
    if (is_plant)
      things.push(
        <g key={index} transform={`translate(${x + 8} 0)`}>
          <path d="M0 -8Q-9 -14 -7 -22Q0 -19 0 -8Q0 -19 7 -22Q9 -14 0 -8Z" fill="#2fa866" />
          <path d="M-5 -9H5L4 0H-4Z" fill="#ff6b4a" />
        </g>,
      );
    else if (chance(board * 17 + index) > 0.14)
      things.push(
        <rect
          key={index}
          x={x}
          y={-room * (0.5 + luck * 0.35)}
          width={wide}
          height={room * (0.5 + luck * 0.35)}
          fill={COLORS[Math.floor(chance(board * 7 + index) * COLORS.length)]}
        />,
      );
    x += wide + 1;
  }
  return things;
}

/** The shelf, as large as its cells say. Its corner is a handle, as a selected cell has one. */
export function Drawing({
  width,
  height,
  boards,
  onResize,
}: {
  width: number;
  height: number;
  boards: number;
  onResize: (width: number, height: number) => void;
}) {
  const svg = useRef<SVGSVGElement>(null);
  const left = -width / 2;
  const top = FLOOR - height;
  const count = Math.min(40, Math.max(2, Math.round(boards) || 2));
  const gap = (height - 4) / (count - 1);

  function pull(event: PointerEvent) {
    const matrix = svg.current?.getScreenCTM();
    if (!matrix || !event.currentTarget.hasPointerCapture(event.pointerId)) return;
    const at = new DOMPoint(event.clientX, event.clientY).matrixTransform(matrix.inverse());
    const next = [within(at.x * 2, "width"), within(FLOOR - at.y, "height")] as const;
    if (next[0] !== width || next[1] !== height) onResize(...next);
  }

  function step(key: string): readonly [number, number] | undefined {
    if (key === "ArrowRight") return [STEP, 0];
    if (key === "ArrowLeft") return [-STEP, 0];
    if (key === "ArrowUp") return [0, STEP];
    if (key === "ArrowDown") return [0, -STEP];
    return undefined;
  }

  return (
    <svg ref={svg} className="shelf" viewBox="-190 0 380 256" style={{ background: WALL }}>
      <rect x="-600" y={FLOOR} width="1200" height="400" style={{ fill: GROUND }} />
      {width > 0 && (
        <>
          <g style={{ fill: WOOD }}>
            <rect x={left} y={top} width="4" height={height} />
            <rect x={-left - 4} y={top} width="4" height={height} />
            {Array.from({ length: count }, (_, board) => (
              <rect key={board} x={left} y={top + board * gap} width={width} height="4" />
            ))}
          </g>
          {Array.from({ length: count - 1 }, (_, board) => (
            <g key={board} transform={`translate(${left} ${top + (board + 1) * gap})`}>
              <Things board={board} width={width} room={gap - 4} />
            </g>
          ))}
          <text x="0" y={top - 7} fontSize="10">
            {width} cm
          </text>
          <text x={left - 26} y={top + height / 2} fontSize="10">
            {height} cm
          </text>
          <g
            className="shelf-handle"
            role="slider"
            tabIndex={0}
            aria-label="Size of the shelf"
            aria-valuenow={width}
            aria-valuetext={`${width} by ${height} cm`}
            transform={`translate(${-left} ${top})`}
            onPointerDown={(event) => event.currentTarget.setPointerCapture(event.pointerId)}
            onPointerMove={pull}
            onKeyDown={(event) => {
              const by = step(event.key);
              if (by === undefined) return;
              event.preventDefault();
              onResize(within(width + by[0], "width"), within(height + by[1], "height"));
            }}
          >
            {/* A finger needs more room than the handle shows. */}
            <rect x="-22" y="-22" width="44" height="44" fill="transparent" />
            <rect className="shelf-corner" x="-7" y="-7" width="14" height="14" />
          </g>
        </>
      )}
    </svg>
  );
}
