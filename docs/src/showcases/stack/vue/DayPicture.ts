import { defineComponent, h, type PropType } from "vue";

import { PEOPLE, ROLE_NAMES, ROLES, type Role, time } from "./cafe.js";
import { type Day, gapAt, whoFills } from "./day.js";

/** How far beside a gap a finger may press: together at least 44 pixels. */
const FINGER_REACH = 22;

/** The gap that a press means: the one under it, or for a finger the nearest one. */
function pressed_gap(event: MouseEvent): HTMLButtonElement | undefined {
  const { target, currentTarget, clientX: x, clientY: y } = event;
  if (target instanceof HTMLButtonElement) return target;
  if (!(currentTarget instanceof Element) || !matchMedia("(pointer: coarse)").matches) return;
  return [...currentTarget.querySelectorAll<HTMLButtonElement>("button:enabled")]
    .map((button) => {
      const { left, right, top, bottom } = button.getBoundingClientRect();
      return {
        button,
        far: Math.hypot(Math.max(left - x, 0, x - right), Math.max(top - y, 0, y - bottom)),
      };
    })
    .filter(({ far }) => far <= FINGER_REACH)
    .sort((a, b) => a.far - b.far)[0]?.button;
}

/** A square for each person and half hour, over the sheet's columns, and one with a plus for each empty place. */
export const DayPicture = defineComponent({
  props: { day: { type: Object as PropType<Day>, required: true }, lit: Number },
  emits: {
    light: (_person?: number) => true,
    select: (_person: number, _slot: number) => true,
    fill: (_role: Role, _slot: number) => true,
  },
  setup(props, { emit }) {
    let pressed: MouseEvent | undefined;

    // After a press the squares move under the mouse: wait until the mouse moves, too.
    function light(event: MouseEvent, person?: number) {
      const { clientX, clientY } = event;
      if (pressed && Math.hypot(clientX - pressed.clientX, clientY - pressed.clientY) < 3) return;
      pressed = undefined;
      emit("light", person);
    }

    function press(event: MouseEvent) {
      const { role, slot } = pressed_gap(event)?.dataset ?? {};
      if (role === undefined) return;
      event.stopPropagation();
      emit("fill", role as Role, Number(slot));
      pressed = event;
    }

    function square(person: number, slot: number) {
      const somebody = PEOPLE[person];
      if (somebody === undefined) return null;
      const is_lit = person === props.lit;
      const is_start = !props.day.working[slot - 1]?.includes(person);
      return h(
        "span",
        {
          key: somebody.name,
          "data-lit": is_lit || undefined,
          style: { background: ROLES[somebody.role].color },
          onClick: () => emit("select", person, slot),
          onPointermove: (event: PointerEvent) => light(event, person),
          onPointerleave: (event: PointerEvent) => light(event),
        },
        is_start || is_lit ? somebody.name : "",
      );
    }

    function gaps(role: Role, slot: number) {
      const count = props.day.missing[role][slot] ?? 0;
      if (count === 0) return [];
      const { from, to } = gapAt(props.day, role, slot);
      const is_free = whoFills(props.day, role, slot) !== undefined;
      const label = `${is_free ? "Add" : "Nobody free"}: ${role}, ${time(from)} to ${time(to + 1)}`;
      return Array.from({ length: count }, (_, i) =>
        h(
          "button",
          {
            key: `${role}${i}`,
            type: "button",
            disabled: !is_free,
            title: label,
            "aria-label": label,
            // The keyboard stops once at each gap.
            tabindex: slot === from && i === 0 ? 0 : -1,
            "data-role": role,
            "data-slot": slot,
            style: { borderColor: ROLES[role].color },
          },
          is_free ? "+" : "none",
        ),
      );
    }

    return () => {
      const { name, hours, pay, working, missing, slotWidth } = props.day;
      const empty = Object.values(missing)
        .flat()
        .reduce((sum, count) => sum + count, 0);
      return h("div", { class: "cafe", style: { "--slot": `${slotWidth}px` } }, [
        h("div", { class: "cafe__facts" }, [
          h("h2", name),
          h("p", [
            h("b", hours),
            " hours, ",
            h("b", `$${Math.round(pay).toLocaleString("en-US")}`),
          ]),
          h("p", { class: empty > 0 ? "cafe__empty" : undefined }, [
            h("b", empty),
            empty === 1 ? " place is empty" : " places are empty",
          ]),
          h(
            "ul",
            ROLE_NAMES.map((role) =>
              h("li", [h("i", { style: { background: ROLES[role].color } }), role]),
            ),
          ),
        ]),
        h(
          "div",
          {
            class: "cafe__day",
            "data-lit": props.lit === undefined ? undefined : "",
            onClickCapture: press,
          },
          working.map((people, slot) =>
            h("div", { "data-time": slot % 4 ? undefined : 7 + slot / 2 }, [
              ...people.map((person) => square(person, slot)),
              ...ROLE_NAMES.flatMap((role) => gaps(role, slot)),
            ]),
          ),
        ),
      ]);
    };
  },
});
