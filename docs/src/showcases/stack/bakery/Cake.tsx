/** @jsxImportSource react */
import type { Order } from "./orders.js";

const LOOKS: Readonly<Record<string, { cake: string; icing: string; dots: string }>> = {
  Chocolate: { cake: "#6b3f28", icing: "#f6d9c2", dots: "#ff7d5c" },
  Strawberry: { cake: "#ffd9a8", icing: "#ff8fa3", dots: "#ffffff" },
  Lemon: { cake: "#fff0b8", icing: "#ffd23d", dots: "#2fcf8e" },
  Blueberry: { cake: "#f1e3cf", icing: "#7d7bff", dots: "#ffd23d" },
  Vanilla: { cake: "#ffe3b3", icing: "#fffaf0", dots: "#ff8fa3" },
  Pistachio: { cake: "#e8d6b0", icing: "#8fd19a", dots: "#6b3f28" },
};
const CANDLES = ["#5b8cff", "#ff7d5c", "#2fcf8e"];
const [MIDDLE, PLATE, HEIGHT] = [60, 104, 27];

const steps = (count: number) => Array.from({ length: count }, (_, i) => i);

/** The icing of a layer: a band that ends in drops, long and short in turn. */
function icing(left: number, top: number, width: number): string {
  const count = Math.round(width / 12);
  const step = width / count;
  const drops = steps(count).map((i) => `q${-step / 2} ${i % 2 ? 5 : 10} ${-step} 0`);
  return `M${left} ${top}h${width}v7${drops.join("")}z`;
}

/** A cake as its order has it: flavour, layers and candles. */
export function Cake({ order }: { order: Order }) {
  const look = LOOKS[String(order.cake)] ?? LOOKS.Vanilla!;
  const layers = Math.max(1, Math.min(4, Number(order.layers) || 1));
  const candles = Math.max(0, Math.min(12, Number(order.candles) || 0));
  const width = (layer: number) => 92 - layer * 17;
  const top = PLATE - layers * HEIGHT;
  const free = width(layers - 1) - 10;
  return (
    <svg aria-hidden="true" preserveAspectRatio="xMidYMax meet" viewBox="0 -28 120 142">
      <path className="cake__plate" d="M6 104h108v5h-44v5h-20v-5h-44z" />
      {steps(layers).map((layer) => {
        const [wide, left] = [width(layer), MIDDLE - width(layer) / 2];
        const y = PLATE - (layer + 1) * HEIGHT;
        const dots = 3 + layers - layer;
        return (
          <g key={layer}>
            <rect fill={look.cake} height={HEIGHT} width={wide} x={left} y={y} />
            <path d={icing(left - 2, y, wide + 4)} fill={look.icing} />
            {steps(dots).map((dot) => (
              <circle
                cx={left + 8 + (dot * (wide - 16)) / (dots - 1)}
                cy={y + 19}
                fill={look.dots}
                key={dot}
                r={2}
              />
            ))}
          </g>
        );
      })}
      {steps(candles).map((candle) => {
        const x = MIDDLE - free / 2 + free * (candles === 1 ? 0.5 : candle / (candles - 1));
        return (
          <g key={candle}>
            <rect fill={CANDLES[candle % 3]} height={13} width={2.4} x={x - 1.2} y={top - 13} />
            <path d={`M${x} ${top - 21}q3.4 5 0 8q-3.4 -3 0 -8`} fill="#ffb020" />
          </g>
        );
      })}
    </svg>
  );
}
