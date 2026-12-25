/** @jsxImportSource react */
import type { Grid } from "@sheetwrite/core";
import { type CSSProperties, type ReactNode, useEffect, useRef, useState } from "react";

import { COLORS, EVENING, type Evening, OPEN, people, type Role } from "./friday.js";

/** Tells the page's guide, which shows places in the sheet, that the grid is there. */
export const GRID_READY = "planner-grid-ready";

const SQUARE = 17;
const SKY = "light-dark(#fff2d9, #241c33)";
/** From the bottom of a stack to its top. */
const LAYERS: readonly Role[] = ["Kitchen", "Floor", "Bar"];
const order = LAYERS.flatMap((role) =>
  people.flatMap((person, index) => (person.role === role ? [index] : [])),
);

/** Over each half hour of the sheet, a square for each person who is there. */
export function Chart(props: { evening: Evening; grid: Grid | null; children?: ReactNode }) {
  const { evening, grid } = props;
  const [scroll, setScroll] = useState(0);
  useEffect(() => grid?.on("scroll", ({ scrollLeft }) => setScroll(scrollLeft)), [grid]);
  const section = useRef<HTMLElement>(null);
  useEffect(() => {
    if (!grid) return;
    section.current?.dispatchEvent(new CustomEvent(GRID_READY, { bubbles: true, detail: grid }));
  }, [grid]);

  const { slot: width, left } = EVENING;
  return (
    <section
      ref={section}
      className="evening"
      aria-label="People here, for each half hour"
      style={{ background: SKY, "--evening-left": `${left}px` } as CSSProperties}
    >
      <div className="evening-hours">
        <div style={{ transform: `translateX(${-scroll}px)` }}>
          {evening.needed.map((needed, slot) => {
            const here = order.filter((person) => evening.shifts[person]?.[slot]);
            const place = (level: number, levels = 0): CSSProperties => ({
              left: slot * width,
              width,
              bottom: level * SQUARE,
              height: levels * SQUARE,
            });
            return [
              needed > here.length && (
                <i
                  key={`hole${slot}`}
                  className="hole"
                  style={place(here.length, needed - here.length)}
                />
              ),
              <i key={`need${slot}`} className="need" style={place(needed)} />,
              ...here.map((person, level) => (
                <i
                  key={`${person}-${slot}`}
                  className="person"
                  style={
                    {
                      left: slot * width + 2,
                      width: width - 4,
                      background: COLORS[people[person]!.role],
                      // It rises from its cell in the sheet, straight below.
                      "--cell": `${(person + 6) * 28}px`,
                      "--level": `${-level * SQUARE}px`,
                      animationDelay: `${slot * 35}ms`,
                    } as CSSProperties
                  }
                />
              )),
            ];
          })}
        </div>
      </div>
      <div
        className="evening-message"
        style={{ "--hole": `${OPEN.from * width - scroll}px` } as CSSProperties}
      >
        {props.children}
      </div>
      <output>
        <strong>{evening.missing}</strong> {evening.missing === 1 ? "person" : "people"} missing
        <span>
          <strong>${Math.round(evening.pay)}</strong> tonight
        </span>
      </output>
    </section>
  );
}

export function Message(props: { from: string; text: string; children: ReactNode }) {
  return (
    <div className="message">
      <svg viewBox="0 0 34 26" aria-hidden="true">
        <path d="M2 2h30v22H2z" fill="#b9d6a3" stroke="#0d1f17" strokeWidth="3" />
        <path
          d="m8 8 5 5m0-5-5 5m13-5 5 5m0-5-5 5M13 19q4-3 8 0"
          fill="none"
          stroke="#0d1f17"
          strokeWidth="2"
        />
      </svg>
      <p>
        <b>{props.from}:</b> {props.text}
      </p>
      <div>{props.children}</div>
    </div>
  );
}
