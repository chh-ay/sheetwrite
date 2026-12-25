import { type JSX, Show } from "solid-js";

import { CELL_PICTURES } from "./pictures.js";
import { stillOf } from "./stage.js";

/** The still of a picture with the cell. `play.ts` moves it once it comes into view. */
export default function CellPicture(
  props: Readonly<{ name: string; isCard?: boolean }>,
): JSX.Element {
  const picture = CELL_PICTURES[props.name];
  if (picture === undefined) throw new Error(`No picture of the cell named "${props.name}"`);

  const { scene, alt, caption } = picture;
  const margin = props.isCard ? 0 : (scene.margin ?? 0);
  const drawing = (
    <svg
      class={props.isCard ? "cell-picture sw-card__art" : "cell-picture"}
      viewBox={`${-margin} 0 ${scene.width + 2 * margin} ${scene.height}`}
      role="img"
      aria-label={alt}
      data-cell-scene={props.name}
      innerHTML={stillOf(scene)}
    />
  );
  return (
    <Show when={!props.isCard} fallback={drawing}>
      <figure class="cell-figure">
        {drawing}
        <Show when={caption}>
          <figcaption>{caption}</figcaption>
        </Show>
      </figure>
    </Show>
  );
}
