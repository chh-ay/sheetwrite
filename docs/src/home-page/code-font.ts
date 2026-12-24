import codeFont from "@docs/fonts/recursive-mono-latin-400-700.woff2?url";
import atSignFont from "@docs/fonts/source-code-pro-at-400-700.woff2?url";

/**
 * The code font for cells. The site's own "Recursive Mono" is `font-display: optional`: when it
 * comes after the first paint, a canvas can't use it on that visit, and a cell names no fallback.
 */
export const CELL_CODE_FONT = "Sheetwrite Cell Code";

const WEIGHTS = "400 700";

/** Loads the font; without it the command shows in the sheet's own font. */
export async function loadCellCodeFont(): Promise<void> {
  const faces = [
    new FontFace(CELL_CODE_FONT, `url(${codeFont})`, { weight: WEIGHTS }),
    // As on the rest of the site, the @ comes from another font. The later face wins.
    new FontFace(CELL_CODE_FONT, `url(${atSignFont})`, { weight: WEIGHTS, unicodeRange: "U+0040" }),
  ];
  for (const face of faces) document.fonts.add(face);
  await Promise.allSettled(faces.map((face) => face.load()));
}
