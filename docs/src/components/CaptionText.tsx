import { For, type JSX } from "solid-js";

import { captionParts, SHORT_CODE_CLASS, SHORT_CODE_LENGTH } from "../lib/inline-code.js";

/** A caption string, with each run between backticks as inline code. */
export function CaptionText(props: Readonly<{ text: string }>): JSX.Element {
  return (
    <For each={captionParts(props.text)}>
      {(part) =>
        part.isCode ? (
          <code class={part.text.length <= SHORT_CODE_LENGTH ? SHORT_CODE_CLASS : undefined}>
            {part.text}
          </code>
        ) : (
          part.text
        )
      }
    </For>
  );
}
