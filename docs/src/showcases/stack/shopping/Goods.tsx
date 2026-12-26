/** @jsxImportSource react */
import type { ReactNode } from "react";

import { THINGS } from "./list.js";

interface GoodsProps {
  /** Who has each thing: "You", "Sam" or nobody. */
  readonly has: readonly string[];
  readonly onTake: (thing: number) => void;
}

/** Everything on the list as a picture, in the colour of the one who has it. */
export function Goods({ has, onTake }: GoodsProps) {
  const left = has.filter((who) => who === "").length;
  return (
    <section className="shopping__goods">
      <p>
        <b>{left}</b> {left === 1 ? "thing" : "things"} to get
      </p>
      <div>
        {THINGS.map(([name], thing) => (
          <button
            aria-pressed={has[thing] !== ""}
            data-who={has[thing] || undefined}
            key={name}
            onClick={() => onTake(thing)}
            type="button"
          >
            <svg aria-hidden="true" viewBox="0 0 80 80">
              {DRAWINGS[name]}
            </svg>
            {name}
          </button>
        ))}
      </div>
    </section>
  );
}

const DRAWINGS: Readonly<Record<string, ReactNode>> = {
  Milk: (
    <>
      <path d="M24 30l8-14h16l8 14v40H24z" fill="#f4f8ff" stroke="#9db4d6" strokeWidth="2" />
      <path d="M24 40h32v18H24zM32 16h16v-6H32z" fill="#4b8df0" />
    </>
  ),
  Eggs: (
    <>
      <path d="M10 42h60l-6 24H16z" fill="#b9a58c" />
      <path
        d="M14 42q0-20 8-20t8 20zM32 42q0-20 8-20t8 20zM50 42q0-20 8-20t8 20z"
        fill="#fbe9d2"
        stroke="#d9bd97"
        strokeWidth="1.5"
      />
    </>
  ),
  Bread: (
    <>
      <path d="M12 38q0-16 28-16t28 16q0 6-5 8v20H17V46q-5-2-5-8" fill="#c9873f" />
      <path
        d="M26 30l6 8M38 28l6 8M50 30l6 8"
        stroke="#f2c98d"
        strokeLinecap="round"
        strokeWidth="4"
      />
    </>
  ),
  Apples: (
    <>
      <path
        d="M40 26q-10-8-20 0q-10 10-2 28q8 16 22 12q14 4 22-12q8-18-2-28q-10-8-20 0"
        fill="#e2413b"
      />
      <path
        d="M40 26q0-10 6-14"
        fill="none"
        stroke="#6b4020"
        strokeLinecap="round"
        strokeWidth="4"
      />
      <path d="M46 16q10-6 14 2q-8 6-14-2" fill="#53a653" />
    </>
  ),
  Cheese: (
    <>
      <path d="M10 48L58 20q12 6 12 28z" fill="#ffd45c" />
      <path d="M10 48h60v18H10z" fill="#f7b92e" />
      <circle cx="28" cy="57" fill="#dc9612" r="4" />
      <circle cx="50" cy="59" fill="#dc9612" r="5" />
      <circle cx="54" cy="38" fill="#efb332" r="4" />
    </>
  ),
  Bananas: (
    <>
      <path
        d="M16 22q2 34 44 38q8 0 8-6q-32-4-42-34z"
        fill="#ffd838"
        stroke="#d9a916"
        strokeWidth="2"
      />
      <path
        d="M22 18q12 28 46 30"
        fill="none"
        stroke="#ffe98a"
        strokeLinecap="round"
        strokeWidth="7"
      />
      <path d="M15 23l6-9l7 5z" fill="#7a5a1a" />
    </>
  ),
  Carrots: (
    <>
      <path d="M20 66q8-32 26-42q12 2 10 14q-12 22-36 28" fill="#ff8a2b" />
      <path d="M34 46l8 4M42 34l8 5" stroke="#d9661a" strokeLinecap="round" strokeWidth="3" />
      <path
        d="M50 26q-2-14 6-18M52 27q8-12 16-10M53 30q10-2 16 4"
        fill="none"
        stroke="#4aa05a"
        strokeLinecap="round"
        strokeWidth="4.5"
      />
    </>
  ),
  Tomatoes: (
    <>
      <circle cx="28" cy="48" fill="#e9422e" r="18" />
      <circle cx="54" cy="50" fill="#f2583f" r="17" />
      <path
        d="M20 33l8 4l8-5M46 36l8 4l8-5"
        fill="none"
        stroke="#3f9150"
        strokeLinecap="round"
        strokeLinejoin="round"
        strokeWidth="4.5"
      />
    </>
  ),
  Fish: (
    <>
      <path d="M12 40q22-26 44-4l14-12v34l-14-12q-22 22-44-6" fill="#5fa8d6" />
      <path d="M34 28q6 12 0 25" fill="none" stroke="#2f78a8" strokeWidth="3" />
      <circle cx="23" cy="37" fill="#173a52" r="3" />
    </>
  ),
  Coffee: (
    <>
      <path d="M22 20h36l4 48H18z" fill="#6b4329" />
      <path d="M22 20h36v-8H22z" fill="#8a5a3a" />
      <path d="M20 38h40v18H20z" fill="#f4e4cc" />
      <path d="M34 52q-6-8 6-12q10 6 0 12z" fill="#6b4329" />
    </>
  ),
  Juice: (
    <>
      <path d="M26 26h28v44H26z" fill="#ffa92e" />
      <path d="M26 26l6-8h16l6 8z" fill="#ffd28a" />
      <path d="M44 18l6-10h8" fill="none" stroke="#d2452b" strokeLinecap="round" strokeWidth="4" />
      <circle cx="40" cy="48" fill="#ff8a1f" r="7.5" stroke="#fff" strokeWidth="3" />
    </>
  ),
  Honey: (
    <>
      <path d="M20 30h40q6 8 4 22q-2 16-8 16H24q-6 0-8-16q-2-14 4-22" fill="#ffbe2e" />
      <path d="M20 30h40v-10H20z" fill="#a8743a" />
      <path d="M24 42h32v14H24z" fill="#fff3d1" />
      <path d="M34 49h12" stroke="#d99a1c" strokeLinecap="round" strokeWidth="4" />
    </>
  ),
};
