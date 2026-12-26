/** @jsxImportSource react */
import type { ReactNode } from "react";

/** Where the flowers of a bunch are, the front ones last. */
const SPOTS = [
  [93, 65],
  [28, 64],
  [72, 60],
  [50, 58],
  [82, 46],
  [38, 46],
  [60, 34],
] as const;

const petals = (count: number, petal: ReactNode) =>
  Array.from({ length: count }, (_, i) => (
    <g key={i} transform={`rotate(${(i * 360) / count})`}>
      {petal}
    </g>
  ));

/** One flower of each kind, around its own middle. */
const HEADS: Readonly<Record<string, ReactNode>> = {
  Roses: (
    <>
      <circle fill="#c5203e" r="13" />
      <path
        d="M-9 -2a9 9 0 0 1 18 0a9 9 0 0 1 -14 7M-4 -1a4.5 4.5 0 0 1 9 0a5 5 0 0 1 -6 4"
        fill="none"
        stroke="#8c1029"
        strokeLinecap="round"
        strokeWidth="2.4"
      />
    </>
  ),
  Tulips: (
    <path
      d="M-11 -9l6 5l5 -9l5 9l6 -5q3 22 -11 22t-11 -22z"
      fill="#ff6f91"
      stroke="#e24c72"
      strokeLinejoin="round"
      strokeWidth="1.5"
    />
  ),
  Sunflowers: (
    <>
      {petals(12, <ellipse cy="-12" fill="#ffbf1f" rx="3.6" ry="7" />)}
      <circle fill="#6b4020" r="8" />
    </>
  ),
  Lavender: [-16, -10, -4, 2, 8].map((y) => (
    <g key={y}>
      <ellipse cx="-3.5" cy={y} fill="#8d6fe0" rx="4" ry="4.5" />
      <ellipse cx="3.5" cy={y + 1} fill="#a58cf0" rx="4" ry="4.5" />
    </g>
  )),
  Daisies: (
    <>
      {petals(
        10,
        <ellipse cy="-9" fill="#ffffff" rx="3.2" ry="6.5" stroke="#d5dbe2" strokeWidth="0.8" />,
      )}
      <circle fill="#ffc62e" r="5" />
    </>
  ),
  Lilies: (
    <>
      {petals(
        6,
        <path d="M0 0q-6 -9 0 -18q6 9 0 18" fill="#ff9a4d" stroke="#e97a27" strokeWidth="0.8" />,
      )}
      <circle fill="#7a3a10" r="3" />
    </>
  ),
  Peonies: (
    <>
      <circle fill="#f7a8cf" r="15" />
      {petals(7, <circle cy="-9" fill="#f48cbf" r="6.5" />)}
      <circle fill="#fbd0e5" r="7" />
    </>
  ),
  Poppies: (
    <>
      {petals(4, <circle cy="-7" fill="#ef4a2f" r="8.5" />)}
      <circle fill="#2b1a1a" r="5" />
    </>
  ),
};

/** A bucket of one kind of flower. */
export function Bunch({ flower }: { flower: string }) {
  return (
    <svg aria-hidden="true" preserveAspectRatio="xMidYMax meet" viewBox="8 12 104 153">
      {SPOTS.map(([x, y]) => (
        <path
          d={`M60 128Q${(60 + x) / 2} ${(y + 128) / 2 + 6} ${x} ${y}`}
          fill="none"
          key={x}
          stroke="#3f8f55"
          strokeWidth="3"
        />
      ))}
      <path
        d="M60 120q-30 -8 -40 -34q26 4 40 34M60 122q28 -10 38 -36q-26 6 -38 36"
        fill="#57ab6c"
      />
      {SPOTS.map(([x, y]) => (
        <g key={x} transform={`translate(${x} ${y})`}>
          {HEADS[flower]}
        </g>
      ))}
      <path d="M32 112h56l-7 52H39z" fill="#8fa6b5" />
      <path d="M29 108h62v9H29z" fill="#a9bdca" />
      <path d="M42 122l4 36" stroke="#c3d3dd" strokeLinecap="round" strokeWidth="4" />
    </svg>
  );
}
