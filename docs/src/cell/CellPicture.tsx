import { type JSX, Show } from "solid-js";

import { CELL_PICTURES } from "./pictures.js";
import { stillOf, VIEW } from "./stage.js";

/** The still of a picture with the cell. `play.ts` moves it once it comes into view. */
export default function CellPicture(
  props: Readonly<{ name: string; place?: "card" }>,
): JSX.Element {
  const picture = CELL_PICTURES[props.name];
  if (picture === undefined) throw new Error(`No picture of the cell named "${props.name}"`);

  const { scene, alt, caption } = picture;
  const drawing = (
    <svg
      class={props.place === "card" ? "cell-picture sw-card__art" : "cell-picture"}
      viewBox={VIEW}
      role="img"
      aria-label={alt}
      data-cell-scene={props.name}
      innerHTML={stillOf(scene)}
    />
  );
  return (
    <Show when={props.place !== "card"} fallback={drawing}>
      <figure class="cell-figure">
        {drawing}
        <Show when={caption}>
          <figcaption>{caption}</figcaption>
        </Show>
      </figure>
    </Show>
  );
}
