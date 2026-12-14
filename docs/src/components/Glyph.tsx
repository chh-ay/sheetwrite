import { type GlyphName, glyphMarkup } from "@docs/lib/glyphs.js";
import { Show } from "solid-js";

/** One product glyph (lib/glyphs.ts), decorative: the text beside it names the thing. */
export function Glyph(props: { readonly name: GlyphName; readonly class?: string }) {
  const markup = glyphMarkup(props.name);
  const class_name = `sw-glyph${props.class === undefined ? "" : ` ${props.class}`}`;
  return (
    <Show
      fallback={
        <span
          aria-hidden="true"
          class={class_name}
          style={markup.kind === "sheet" ? markup.style : undefined}
        />
      }
      when={markup.kind === "sprite" ? markup.href : undefined}
    >
      {(href) => (
        <svg aria-hidden="true" class={class_name}>
          <use href={href()} />
        </svg>
      )}
    </Show>
  );
}
