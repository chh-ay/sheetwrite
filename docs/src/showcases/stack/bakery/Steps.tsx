/** @jsxImportSource react */
import { type PointerEvent, useRef, useState } from "react";

import { Cake } from "./Cake.js";
import { type Order, STEPS } from "./orders.js";

/** How far a pointer moves before a press becomes a pull. */
const PULL = 6;

/** The step under the pointer; the pulled cake itself lets the pointer through. */
const step_at = ({ clientX, clientY }: PointerEvent) =>
  document.elementFromPoint(clientX, clientY)?.closest<HTMLElement>("[data-step]")?.dataset.step;

function clock(time: Order["time"]): string {
  const minutes = Math.round((Number(time) || 0) * 24 * 60);
  return `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, "0")}`;
}

/** The orders in their three steps. A cake is pulled from one to the next, or moved with the arrow keys. */
export function Steps(props: {
  orders: readonly Order[];
  selected: string | undefined;
  onSelect: (id: string) => void;
  onMove: (id: string, step: string) => void;
}) {
  const { orders, selected, onSelect, onMove } = props;
  const [pull, setPull] = useState<{ id: string; x: number; y: number; to?: string }>();
  const start = useRef<{ x: number; y: number }>(undefined);
  const was_pulled = useRef(false);

  function follow(event: PointerEvent, id: string) {
    if (start.current === undefined) return;
    const [x, y] = [event.clientX - start.current.x, event.clientY - start.current.y];
    if (pull === undefined && Math.hypot(x, y) < PULL) return;
    was_pulled.current = true;
    setPull({ id, x, y, to: step_at(event) });
  }

  function drop(event: PointerEvent, order: Order) {
    start.current = undefined;
    if (pull === undefined) return;
    const step = step_at(event);
    setPull(undefined);
    if (step !== undefined && step !== order.step) onMove(order.id, step);
  }

  function press(order: Order, key: string) {
    const at = STEPS.findIndex((step) => step === order.step);
    const step = STEPS[at + (key === "ArrowRight" ? 1 : key === "ArrowLeft" ? -1 : 0)];
    if (step !== undefined && step !== order.step) onMove(order.id, step);
  }

  return (
    <div className="bakery">
      {STEPS.map((step) => {
        const here = orders.filter((order) => order.step === step);
        const is_target = pull?.to === step && !here.some(({ id }) => id === pull.id);
        return (
          <section
            data-step={step}
            data-target={is_target || undefined}
            key={step}
            style={{ flexGrow: Math.max(2, here.length) }}
          >
            <h2>
              {step} <span>{here.length}</span>
            </h2>
            <div>
              {here.map((order) => (
                <button
                  aria-keyshortcuts="ArrowLeft ArrowRight"
                  aria-pressed={order.id === selected}
                  data-pulled={pull?.id === order.id || undefined}
                  key={order.id}
                  onClick={() => {
                    if (!was_pulled.current) onSelect(order.id);
                  }}
                  onKeyDown={({ key }) => press(order, key)}
                  onPointerCancel={() => {
                    start.current = undefined;
                    setPull(undefined);
                  }}
                  onPointerDown={(event) => {
                    event.currentTarget.setPointerCapture(event.pointerId);
                    start.current = { x: event.clientX, y: event.clientY };
                    was_pulled.current = false;
                  }}
                  onPointerMove={(event) => follow(event, order.id)}
                  onPointerUp={(event) => drop(event, order)}
                  style={
                    pull?.id === order.id
                      ? { transform: `translate(${pull.x}px, ${pull.y}px)` }
                      : undefined
                  }
                  type="button"
                >
                  <Cake order={order} />
                  <b>{order.customer}</b> <span>{clock(order.time)}</span>
                </button>
              ))}
            </div>
          </section>
        );
      })}
    </div>
  );
}
