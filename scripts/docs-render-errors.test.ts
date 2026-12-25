import { describe, expect, it } from "bun:test";

import {
  apiPageBackticks,
  brokenIconReferences,
  captionBackticks,
  elementIds,
  renderErrors,
} from "./docs-render-errors.js";

/**
 * A page's hydration script as the docs build writes it when a diagram box
 * holds three lines under its title: the kit throws, and Solid serializes the
 * error into the page instead of failing the build.
 */
const OVERFULL_BOX_PAGE = String.raw`<main><h2 id="release-retained-engine-memory">Release retained engine memory</h2></main><script>_$HY.r["0000000010000"]=$R[0]=Object.assign(new Error("The box \"Release\" has 3 lines under its title; keep it to 2"),{stack:"Error: The box \"Release\" has 3 lines under its title; keep it to 2\n    at checkText"})</script>`;

describe("render errors in prerendered pages", () => {
  it("finds the error a figure box over the kit's text limit leaves in the page", () => {
    expect(renderErrors(OVERFULL_BOX_PAGE)).toEqual([
      'Error: The box "Release" has 3 lines under its title; keep it to 2',
    ]);
  });

  it("passes a page whose hydration data holds no error, and an error in a code sample", () => {
    const page = String.raw`<main><pre><code>throw new Error("not a render error")</code></pre></main><script>_$HY.r["0000000010000"]=$R[0]={a:1}</script>`;
    expect(renderErrors(page)).toEqual([]);
  });
});

describe("captions in prerendered pages", () => {
  it("finds a figure caption and a diagram note that show backticks as text", () => {
    const page =
      "<figure><figcaption>Result: call `setViewSort` to sort the view</figcaption></figure>" +
      '<div class="sw-art-diagram"><p data-hk="0-1" class="sw-art-note">' +
      "With `contextMenu: false`, no menu opens.</p></div>";
    expect(captionBackticks(page)).toEqual([
      "Result: call `setViewSort` to sort the view",
      "With `contextMenu: false`, no menu opens.",
    ]);
  });

  it("passes captions whose code renders as code, a backtick inside it included", () => {
    const page =
      '<figure><figcaption>Call <code class="sw-code-token">setViewSort</code></figcaption></figure>' +
      '<p class="sw-art-note">A template literal opens with <code>`</code>.</p>';
    expect(captionBackticks(page)).toEqual([]);
  });
});

describe("icons in prerendered pages", () => {
  const SPRITE = "/assets/site-icons-0a1b2c3d.svg";
  const sprite_ids = elementIds(
    '<svg><symbol id="copy" viewBox="0 0 24 24"/><symbol id="play" viewBox="0 0 24 24"/></svg>',
  );
  const ids_of = (path: string) => (path === SPRITE ? sprite_ids : undefined);

  it("finds an icon the sprite does not have, a sprite the site does not have, and a symbol the page lacks", () => {
    const page =
      `<svg class="sw-icon"><use href="${SPRITE}#copy"></use></svg>` +
      `<svg class="sw-icon"><use href="${SPRITE}#rocket"></use></svg>` +
      '<svg class="sw-icon"><use href="/assets/site-icons-ffffffff.svg#copy"></use></svg>' +
      '<svg class="sw-icon"><use href="#sw-icon-play"></use></svg>';
    expect(brokenIconReferences(page, ids_of)).toEqual([
      `${SPRITE}#rocket`,
      "/assets/site-icons-ffffffff.svg (no such file)",
      "#sw-icon-play",
    ]);
  });

  it("passes icons the sprite has and a drawing's own symbol", () => {
    const page =
      `<svg class="sw-icon"><use href="${SPRITE}#play"></use></svg>` +
      '<svg><defs><marker id="arrow"/></defs><use href="#arrow"></use></svg>';
    expect(brokenIconReferences(page, ids_of)).toEqual([]);
  });
});

describe("API reference pages", () => {
  it("finds doc text that shows backticks instead of code", () => {
    const page =
      '<main><h2 id="throws">Throws</h2><div class="api-cards"><div class="api-card api-field">' +
      '<p class="api-card__doc">``</p></div></div></main>';
    expect(apiPageBackticks(page)).toEqual(["``"]);
  });

  it("passes backticks inside code samples, inline code and the templates of code explanations", () => {
    const page =
      "<main><pre><code>const text = `${value}`;</code></pre>" +
      "<p>Wrap it in <code>`</code>.</p>" +
      '<template class="sw-code-explanations"><span>`T`</span></template></main>' +
      "<script>const a = `b`;</script>";
    expect(apiPageBackticks(page)).toEqual([]);
  });
});
