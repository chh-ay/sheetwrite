/**
 * The Sheetwrite command icon sheet: one 24-unit glyph per cell, drawn on one
 * grammar so the set reads as a family.
 *
 * - One stroke weight (1.6) with round caps and joins; `bold` parts (2.6) only
 *   where weight is the meaning (bold type, thick borders, frozen edges).
 * - Row and column commands draw rows as horizontal lines and columns as
 *   vertical lines, with no outer frame; the cells a command affects are
 *   tinted, so Insert, Hide and Freeze differ by what is tinted.
 * - Border glyphs draw unaffected edges as dotted `guide` parts and the
 *   applied edges solid, as Excel's border menu does.
 *
 * Each row is one command family. `scripts/icon-sheet.ts` lays the rows out on
 * a fixed pitch and generates the sheet SVG, the CSS crops and the name list.
 */

/** A stroke path, or a path with a tone. */
export type GlyphPart = string | { d: string; tone: "tint" | "guide" | "bold" };

type Glyph = readonly [name: string, parts: readonly GlyphPart[]];

const tint = (d: string): GlyphPart => ({ d, tone: "tint" });
const guide = (d: string): GlyphPart => ({ d, tone: "guide" });
const bold = (d: string): GlyphPart => ({ d, tone: "bold" });

/** The outer square of the border family. */
const BOX = "M4 4h16v16H4Z";
/** The rounded left and right edges of one wide cell, for the merge family. */
const CELL_EDGES =
  "M7 5H4.5A1.5 1.5 0 0 0 3 6.5v11A1.5 1.5 0 0 0 4.5 19H7M17 5h2.5A1.5 1.5 0 0 1 21 6.5v11a1.5 1.5 0 0 1-1.5 1.5H17";
/** The inner cross of the border family: the lines between the four quarters. */
const CROSS = "M12 4v16M4 12h16";
const LENS = "M16.5 10.5a6 6 0 1 1-12 0 6 6 0 0 1 12 0Z";
const LENS_HANDLE = "m15 15 5.5 5.5";
const DOCUMENT =
  "M6.5 3H14l4.5 4.5v12A1.5 1.5 0 0 1 17 21H6.5A1.5 1.5 0 0 1 5 19.5v-15A1.5 1.5 0 0 1 6.5 3Z";
const DOCUMENT_FOLD = "M14 3v4.5h4.5";
const LETTER_A = "M3 19 8 6l5 13";
const LETTER_A_BAR = "M4.9 14.5h6.2";
const FUNNEL = "M4 5h16l-6 7.5V19l-4 2v-8.5Z";
/** The funnel beside a second mark: Clear and Reapply. */
const SMALL_FUNNEL = "M3 5h12l-4.5 5.5v6.5l-3 1.5v-8Z";
/** The dotted rows above and below the cells an Insert or Delete glyph tints. */
const ROW_GUIDES = "M3 5h12M3 19h12";
/** One cell between those rows: Insert Cells and Delete Cells. */
const CELL_BOX = "M5 9h8v6H5Z";
/** The edge of the sheet that the sheet tabs hang from, as in the tab bar. */
const TAB_EDGE = "M2.5 5h19";
/** The value and category axes every cartesian chart glyph shares. */
const AXES = "M4 4v16h16";
/** Three rising columns; Insert › Chart uses them as the chart family's face. */
const COLUMNS = "M7 20v-8h2.5v8M11.5 20V7H14v13M16 20V10h2.5v10";
/**
 * A radar chart's outer gridline, a hexagon, and a series's shape inside it:
 * a point on each of the six spokes, each at its own distance from the centre.
 */
const RADAR_WEB = "M12 3l7.8 4.5v9L12 21l-7.8-4.5v-9Z";
const RADAR_SHAPE = "M12 5l5.2 4 1.3 6.75-6.5.75-5.63-1.25.87-6Z";
const COLUMNS_FILL = "M7 12h2.5v8H7ZM11.5 7H14v13h-2.5ZM16 10h2.5v10H16Z";
const PIE = "M20 12a8 8 0 1 1-16 0 8 8 0 0 1 16 0Z";
/** The notice glyphs' shapes: a circle, a warning triangle and a stop sign's octagon. */
const CIRCLE = "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0Z";
const TRIANGLE =
  "M10.3 4.3 2.7 17.5a2 2 0 0 0 1.7 3h15.2a2 2 0 0 0 1.7-3L13.7 4.3a2 2 0 0 0-3.4 0Z";
const OCTAGON = "M8.3 3h7.4L21 8.3v7.4L15.7 21H8.3L3 15.7V8.3Z";
/**
 * Paste's board, narrowed and open at its bottom right, where each paste
 * option draws its mark (Values, Formulas, Formatting and the others).
 */
const PASTE_BOARD =
  "M8.5 4.5h-2A1.5 1.5 0 0 0 5 6v13.5A1.5 1.5 0 0 0 6.5 21H11M17 10V6a1.5 1.5 0 0 0-1.5-1.5h-2";
const PASTE_CLIP = "M9 3h4a.5.5 0 0 1 .5.5v2a.5.5 0 0 1-.5.5H9a.5.5 0 0 1-.5-.5v-2A.5.5 0 0 1 9 3Z";
/** Delete Note's narrower note, with its fold and two lines of text, beside a second mark. */
const NARROW_NOTE_FOLD = "M10 20v-3.5a1.5 1.5 0 0 1 1.5-1.5H15";
const NARROW_NOTE: readonly GlyphPart[] = [
  tint(`${NARROW_NOTE_FOLD}Z`),
  "M4.5 4h9A1.5 1.5 0 0 1 15 5.5V15l-5 5H4.5A1.5 1.5 0 0 1 3 18.5v-13A1.5 1.5 0 0 1 4.5 4Z",
  NARROW_NOTE_FOLD,
  "M6 8.5h6M6 12h3.5",
];

/** A small note, 9 units square from (`x`, `y`), with its fold and a line of text. */
function small_note(x: number, y: number): GlyphPart[] {
  const fold = `M${x + 5.5} ${y + 9}v-2a1.5 1.5 0 0 1 1.5-1.5h2`;
  return [
    tint(`${fold}Z`),
    `M${x + 1.5} ${y}h6a1.5 1.5 0 0 1 1.5 1.5v4l-3.5 3.5h-4a1.5 1.5 0 0 1-1.5-1.5v-6a1.5 1.5 0 0 1 1.5-1.5Z`,
    fold,
    `M${x + 2.5} ${y + 3.5}h4`,
  ];
}
/** A PivotTable's output: the square of PivotTable's glyph, its header row and label column. */
const PIVOT_GRID = "M4 4h16v16H4ZM4 9h16M9 4v16";
/** The same output, small in the top-left corner, beside a gear or a cross. */
const PIVOT_SMALL_GRID = "M3 3h10v10H3ZM3 6.5h10M6.5 3v10";
/** The hole of the small gear at (17, 17). */
const GEAR_HOLE = "M18.3 17a1.3 1.3 0 1 1-2.6 0 1.3 1.3 0 0 1 2.6 0Z";

/** A rectangle with the sheet's 1.5-unit corner radius, as most frames use. */
function frame(x: number, y: number, width: number, height: number): string {
  const r = 1.5;
  const w = width - 2 * r;
  const h = height - 2 * r;
  return `M${x + r} ${y}h${w}a${r} ${r} 0 0 1 ${r} ${r}v${h}a${r} ${r} 0 0 1-${r} ${r}h-${w}a${r} ${r} 0 0 1-${r}-${r}v-${h}a${r} ${r} 0 0 1 ${r}-${r}Z`;
}

/** A sheet tab hanging from `TAB_EDGE`, `width` wide from `x`, with rounded bottom corners. */
function tab(x: number, width: number, bottom: number): string {
  return `M${x} 5v${bottom - 6.5}a1.5 1.5 0 0 0 1.5 1.5h${width - 3}a1.5 1.5 0 0 0 1.5-1.5V5`;
}

/**
 * A gear: `teeth` flat teeth from the `root` radius out to `outer`, centred
 * in the cell or at (`cx`, `cy`) beside another mark.
 */
function gear(teeth: number, outer: number, root: number, cx = 12, cy = 12): string {
  const step = 360 / teeth;
  const point = (radius: number, degrees: number): string => {
    const angle = (degrees * Math.PI) / 180;
    return `${+(cx + radius * Math.sin(angle)).toFixed(1)} ${+(cy - radius * Math.cos(angle)).toFixed(1)}`;
  };
  const corners: string[] = [];
  for (let tooth = 0; tooth < teeth; tooth++) {
    const middle = tooth * step;
    for (const [radius, side] of [
      [root, -0.33],
      [outer, -0.18],
      [outer, 0.18],
      [root, 0.33],
    ] as const)
      corners.push(point(radius, middle + side * step));
  }
  // Points after the first are implicit line-tos.
  return `M${corners.join(" ")}Z`;
}

/**
 * Orientation's letter A, its feet 7 units apart from (`x`, `y`) times
 * `scale`, turned `degrees` counterclockwise about that foot, as the text it
 * turns would be.
 */
function turned_letter_a(x: number, y: number, degrees: number, scale = 1): string[] {
  const radians = (degrees * Math.PI) / 180;
  const point = (across: number, up: number): string => {
    const turned_across = scale * (across * Math.cos(radians) - up * Math.sin(radians));
    const turned_up = scale * (across * Math.sin(radians) + up * Math.cos(radians));
    return `${+(x + turned_across).toFixed(2)} ${+(y - turned_up).toFixed(2)}`;
  };
  return [
    `M${point(0, 0)} ${point(3.5, 9.5)} ${point(7, 0)}`,
    `M${point(1.4, 3.8)} ${point(5.6, 3.8)}`,
  ];
}

export const ICON_ROWS: readonly (readonly Glyph[])[] = [
  // History, clipboard and search.
  [
    ["undo", ["M9 6 4.5 10.5 9 15", "M4.5 10.5H14a5 5 0 0 1 0 10h-3"]],
    ["redo", ["M15 6l4.5 4.5L15 15", "M19.5 10.5H10a5 5 0 0 0 0 10h3"]],
    [
      "paste",
      [
        "M9 4.5H6.5A1.5 1.5 0 0 0 5 6v13.5A1.5 1.5 0 0 0 6.5 21h11a1.5 1.5 0 0 0 1.5-1.5V6a1.5 1.5 0 0 0-1.5-1.5H15",
        "M9.5 3h5a.5.5 0 0 1 .5.5v2a.5.5 0 0 1-.5.5h-5a.5.5 0 0 1-.5-.5v-2a.5.5 0 0 1 .5-.5Z",
        "M8.5 11h7M8.5 14.5h7M8.5 18h4",
      ],
    ],
    [
      "cut",
      [
        "M9 17.5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0Z",
        "M20 17.5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0Z",
        "M8 15.4 16.5 3.5",
        "M16 15.4 7.5 3.5",
      ],
    ],
    [
      "copy",
      [
        "M9.5 8h9A1.5 1.5 0 0 1 20 9.5v10a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 8 19.5v-10A1.5 1.5 0 0 1 9.5 8Z",
        "M16 5.5v-1A1.5 1.5 0 0 0 14.5 3h-9A1.5 1.5 0 0 0 4 4.5v10A1.5 1.5 0 0 0 5.5 16H8",
      ],
    ],
    ["find", [LENS, LENS_HANDLE]],
    ["zoomIn", [LENS, LENS_HANDLE, "M7.5 10.5h6M10.5 7.5v6"]],
    ["zoomOut", [LENS, LENS_HANDLE, "M7.5 10.5h6"]],
    ["autoSum", ["M18 5H6l6.5 7L6 19h12"]],
    [
      "clear",
      [
        tint("M4 15.5a1.5 1.5 0 0 1 0-2.1L8.5 9l6.5 6.5-4.4 4.5H8.5Z"),
        "M8.5 20 4 15.5a1.5 1.5 0 0 1 0-2.1L12.9 4.5a1.5 1.5 0 0 1 2.1 0l4.5 4.5a1.5 1.5 0 0 1 0 2.1L10.6 20Z",
        "M8.5 20H20",
        "M8.5 9 15 15.5",
      ],
    ],
    // Paste's options: the board with the option's mark. Values: digits;
    // Formulas: fx; Formatting: a brush; Transpose: a turning arrow; Paste
    // Link: a chain link; Paste Special…: a document of choices.
    [
      "pasteValues",
      [PASTE_BOARD, PASTE_CLIP, "M14 13.5 15.5 12v9", "M18 13.5a1.75 1.75 0 1 1 3 1.25L18 21h3.5"],
    ],
    [
      "pasteFormulas",
      [
        PASTE_BOARD,
        PASTE_CLIP,
        "M17 12.5h-.5A1.5 1.5 0 0 0 15 14v7M13.5 16H17",
        "m18 16.5 3.5 4.5m0-4.5L18 21",
      ],
    ],
    [
      "pasteFormatting",
      [PASTE_BOARD, PASTE_CLIP, tint("M14 12h7v3.5h-7Z"), "M14 12h7v3.5h-7Z", "M17.5 15.5V21"],
    ],
    [
      "pasteTranspose",
      [PASTE_BOARD, PASTE_CLIP, "M13.5 13H17a2.5 2.5 0 0 1 2.5 2.5V21", "m17.5 19 2 2 2-2"],
    ],
    [
      "pasteLink",
      [
        PASTE_BOARD,
        PASTE_CLIP,
        "M15.5 14.5h-1a2.5 2.5 0 0 0 0 5h1M18 14.5h1a2.5 2.5 0 0 1 0 5h-1M15 17h3.5",
      ],
    ],
    [
      "pasteSpecial",
      [
        PASTE_BOARD,
        PASTE_CLIP,
        "M14.5 11H18l3 3v5.5a1.5 1.5 0 0 1-1.5 1.5h-5a1.5 1.5 0 0 1-1.5-1.5v-7a1.5 1.5 0 0 1 1.5-1.5Z",
        "M18 11v3h3",
        "M15.5 17.5h3",
      ],
    ],
  ],
  // Type.
  [
    [
      "bold",
      [bold("M7 4.5h6.25a3.75 3.75 0 0 1 0 7.5H7Z"), bold("M7 12h7.25a3.75 3.75 0 0 1 0 7.5H7Z")],
    ],
    ["italic", ["M10 4.5h8M6 19.5h8M14 4.5l-4 15"]],
    ["underline", ["M7 4v6.5a5 5 0 0 0 10 0V4", "M5 20.5h14"]],
    [
      "strikethrough",
      [
        "M4 12h16",
        "M16.5 7.5C15.9 5.7 14.1 4.5 12 4.5c-2.6 0-4.5 1.6-4.5 3.6 0 1.4.9 2.4 2.5 3",
        "M8 16.5c.6 1.8 2.4 3 4.5 3 2.6 0 4.5-1.6 4.5-3.6 0-.6-.1-1.1-.4-1.6",
      ],
    ],
    ["textColor", ["M6.5 17 12 4l5.5 13", "M8.4 12.5h7.2"]],
    [
      "fillColor",
      [
        tint("M5 11.5h13l-6.5 6.5Z"),
        "M5 11.5 11.5 5l6.5 6.5-6.5 6.5Z",
        "M9 2.5 11.5 5",
        "M19.5 15c.8 1.1 1.5 2.1 1.5 2.9a1.5 1.5 0 0 1-3 0c0-.8.7-1.8 1.5-2.9Z",
      ],
    ],
    ["fontGrow", [LETTER_A, LETTER_A_BAR, "m15.5 8 3-3 3 3"]],
    ["fontShrink", [LETTER_A, LETTER_A_BAR, "m15.5 5 3 3 3-3"]],
    ["clearFormat", ["M5 5h10", "M10 5v14", "m14 14 6 6", "m20 14-6 6"]],
    ["separator", ["M12 4v16"]],
    // Orientation (Home › Alignment, whose row has no room for all five):
    // the letter turned as the text will be, and an arrow the way it reads.
    ["angleCounterclockwise", [...turned_letter_a(7, 20, 45), "M12 12 20 4", "M17 4h3v3"]],
    ["angleClockwise", [...turned_letter_a(3, 9, -45), "m12 12 8 8", "M20 17v3h-3"]],
    [
      "verticalText",
      [
        ...turned_letter_a(3, 11, 0, 0.85),
        ...turned_letter_a(3, 20.5, 0, 0.85),
        "M16.5 4v16",
        "m13.5 17 3 3 3-3",
      ],
    ],
    ["rotateTextUp", [...turned_letter_a(12, 20, 90), "M17 20V4", "m14 7 3-3 3 3"]],
    ["rotateTextDown", [...turned_letter_a(2.5, 4, -90), "M17 4v16", "m14 17 3 3 3-3"]],
  ],
  // Alignment and merging.
  [
    ["alignLeft", ["M4 6h16M4 10h10M4 14h16M4 18h10"]],
    ["alignCenter", ["M4 6h16M7 10h10M4 14h16M7 18h10"]],
    ["alignRight", ["M4 6h16M10 10h10M4 14h16M10 18h10"]],
    // Vertical alignment: an arrow into the edge the text moves to, as in Excel.
    ["alignTop", ["M4 4h16", "M12 20V8", "m8 12 4-4 4 4"]],
    ["alignMiddle", ["M4 12h16", "M12 3v5.5m-3-3 3 3 3-3", "M12 21v-5.5m-3 3 3-3 3 3"]],
    ["alignBottom", ["M4 20h16", "M12 4v12", "m8 12 4 4 4-4"]],
    ["wrap", ["M4 6h16", "M4 12h12.5a3.5 3.5 0 0 1 0 7H12", "m14 17-2 2 2 2", "M4 18h4"]],
    // Merging: a cell's rounded left and right edges, so the glyph reads as one
    // cell without a full box. Arrows show the direction; Merge & Center shows
    // centered text instead, so it never reads as a face.
    ["merge", [CELL_EDGES, "M6.5 12h4m-2-2 2 2-2 2", "M17.5 12h-4m2-2-2 2 2 2"]],
    [
      "unmerge",
      [CELL_EDGES, guide("M12 5v14"), "M10.5 12h-4m2-2-2 2 2 2", "M13.5 12h4m-2-2 2 2-2 2"],
    ],
    ["mergeAndCenter", [CELL_EDGES, "M8.5 9h7M7 12.5h10M9.5 16h5"]],
    // Indent: the text lines step in from the left edge, and the arrow says
    // which way the next step moves them.
    ["decreaseIndent", ["M4 6h16M11 10h9M11 14h9M4 18h16", "M7.5 9.5 4.5 12l3 2.5"]],
    ["increaseIndent", ["M4 6h16M11 10h9M11 14h9M4 18h16", "M4.5 9.5 7.5 12l-3 2.5"]],
  ],
  // Borders: dotted guides, solid applied edges.
  [
    ["border", [BOX, CROSS]],
    ["borderAll", [BOX, CROSS]],
    ["borderOutside", [BOX, guide(CROSS)]],
    ["borderThickOutside", [bold(BOX), guide(CROSS)]],
    ["borderTop", [guide(BOX), guide(CROSS), "M4 4h16"]],
    ["borderBottom", [guide(BOX), guide(CROSS), "M4 20h16"]],
    ["borderLeft", [guide(BOX), guide(CROSS), "M4 4v16"]],
    ["borderRight", [guide(BOX), guide(CROSS), "M20 4v16"]],
    ["borderNone", [guide(BOX), guide(CROSS)]],
    ["borderInside", [guide(BOX), CROSS]],
    ["borderInsideHorizontal", [guide(BOX), guide("M12 4v16"), "M4 12h16"]],
    ["borderInsideVertical", [guide(BOX), guide("M4 12h16"), "M12 4v16"]],
    // Format Cells › Border's two diagonal buttons.
    ["borderDiagonalUp", [guide(BOX), "M4 20 20 4"]],
    ["borderDiagonalDown", [guide(BOX), "m4 4 16 16"]],
  ],
  // Number formats, links, notes and export.
  [
    [
      "currency",
      [
        "M12 3.5v17",
        "M16.5 7.5c-.6-1.4-2.3-2.5-4.5-2.5-2.5 0-4.3 1.4-4.3 3.3 0 4.3 9 2.4 9 7 0 1.9-1.9 3.2-4.7 3.2-2.3 0-4.1-1.1-4.8-2.6",
      ],
    ],
    [
      "percent",
      [
        "M18.5 5.5l-13 13",
        "M9.2 7a2.2 2.2 0 1 1-4.4 0 2.2 2.2 0 0 1 4.4 0Z",
        "M19.2 17a2.2 2.2 0 1 1-4.4 0 2.2 2.2 0 0 1 4.4 0Z",
      ],
    ],
    // Comma style: a thousands comma before zeros, beside the decimal glyphs.
    [
      "comma",
      [
        // A round dot on the baseline with a short tail, like the decimal glyphs' point.
        bold("M6 13h.01"),
        "M7 13.3c0 1.4-.7 2.5-2 3.2",
        "M13.5 10.5a2 2.6 0 0 1-4 0 2 2.6 0 0 1 4 0Z",
        "M19.5 10.5a2 2.6 0 0 1-4 0 2 2.6 0 0 1 4 0Z",
      ],
    ],
    [
      "decimalIncrease",
      [
        bold("M4.5 13h.01"),
        "M10.5 10.5a2 2.6 0 0 1-4 0 2 2.6 0 0 1 4 0Z",
        "M16.5 10.5a2 2.6 0 0 1-4 0 2 2.6 0 0 1 4 0Z",
        "M5 19h14m-3-2.5 3 2.5-3 2.5",
      ],
    ],
    [
      "decimalDecrease",
      [
        bold("M4.5 13h.01"),
        "M10.5 10.5a2 2.6 0 0 1-4 0 2 2.6 0 0 1 4 0Z",
        "M19 19H5m3-2.5L5 19l3 2.5",
      ],
    ],
    [
      "hyperlink",
      [
        "M10 14a4 4 0 0 0 5.66.34l3-3a4 4 0 0 0-5.66-5.66l-1.7 1.7",
        "M14 10a4 4 0 0 0-5.66-.34l-3 3a4 4 0 0 0 5.66 5.66l1.7-1.7",
      ],
    ],
    [
      "note",
      [
        tint("M14 20v-4.5a1.5 1.5 0 0 1 1.5-1.5H20Z"),
        "M5.5 4h13A1.5 1.5 0 0 1 20 5.5V14l-6 6H5.5A1.5 1.5 0 0 1 4 18.5v-13A1.5 1.5 0 0 1 5.5 4Z",
        "M14 20v-4.5a1.5 1.5 0 0 1 1.5-1.5H20",
        "M8 9h8M8 12.5h5",
      ],
    ],
    ["exportCsv", [DOCUMENT, DOCUMENT_FOLD, "M8 12h7M8 15h7M8 18h4"]],
    [
      "exportXlsx",
      [DOCUMENT, DOCUMENT_FOLD, tint("M8 11h7v7H8Z"), "M8 11h7v7H8ZM11.5 11v7M8 14.5h7"],
    ],
    // Delete Note: a narrower note beside Delete's cross.
    ["deleteNote", [...NARROW_NOTE, "m16.5 9.5 5 5m0-5-5 5"]],
    // Review › Notes. Previous and Next Note: the narrower note beside an
    // arrow back or on. Show/Hide Note: a cell with its note shown beside
    // it; Show All Notes: notes all over.
    ["previousNote", [...NARROW_NOTE, "M21.5 12h-5m2.5-2.5-2.5 2.5 2.5 2.5"]],
    ["nextNote", [...NARROW_NOTE, "M16.5 12h5m-2.5-2.5 2.5 2.5-2.5 2.5"]],
    ["showHideNote", [tint("M3 14h7v6H3Z"), "M3 14h7v6H3Z", "m10 14 2-2", ...small_note(12, 3)]],
    ["showAllNotes", [...small_note(3, 3), ...small_note(12, 12)]],
    // Open Hyperlink: Link's chain, smaller, with Edit Links' arrow out of it.
    [
      "openHyperlink",
      [
        "M7.9 16.1a2.8 2.8 0 0 0 3.96.24l2.1-2.1a2.8 2.8 0 0 0-3.96-3.96l-1.19 1.19",
        "M10.7 13.3a2.8 2.8 0 0 0-3.96-.24l-2.1 2.1a2.8 2.8 0 0 0 3.96 3.96l1.19-1.19",
        "M14.5 3.5h6v6M20.5 3.5l-5 5",
      ],
    ],
    // Number Format…: a value cell holding ".00", the format it sets.
    [
      "pivotNumberFormat",
      [
        frame(3, 6, 18, 12),
        bold("M8 15.5h.01"),
        "M12.5 9.5a1.5 2.5 0 1 1 0 5 1.5 2.5 0 1 1 0-5ZM17 9.5a1.5 2.5 0 1 1 0 5 1.5 2.5 0 1 1 0-5Z",
      ],
    ],
  ],
  // Rows, columns and panes: the tint marks the cells the command touches.
  [
    [
      "insert",
      [
        guide("M3 5h12M3 19h12"),
        tint("M3 9.5h12v5H3Z"),
        "M3 9.5h12M3 14.5h12",
        "M19 9.5v5M16.5 12h5",
      ],
    ],
    [
      "delete",
      [
        guide("M3 5h12M3 19h12"),
        tint("M3 9.5h12v5H3Z"),
        "M3 9.5h12M3 14.5h12",
        "m16.5 9.5 5 5m0-5-5 5",
      ],
    ],
    // Row height and column width: two edges and the size between them.
    [
      "format",
      ["M4 4v16M20 4v16", "M7.5 12h9", "m10 9.5-2.5 2.5 2.5 2.5", "m14 9.5 2.5 2.5-2.5 2.5"],
    ],
    [
      "hideRows",
      [
        guide("M3 4h18M3 20h18"),
        tint("M3 10.8h18v2.4H3Z"),
        "M3 10.8h18M3 13.2h18",
        "M12 5.5v3.3m-1.8-1.8 1.8 1.8 1.8-1.8",
        "M12 18.5v-3.3m-1.8 1.8 1.8-1.8 1.8 1.8",
      ],
    ],
    [
      "unhideRows",
      [
        guide("M3 4h18M3 20h18"),
        tint("M3 10.8h18v2.4H3Z"),
        "M3 10.8h18M3 13.2h18",
        "M12 8.8V5.5m-1.8 1.8L12 5.5l1.8 1.8",
        "M12 15.2v3.3m-1.8-1.8 1.8 1.8 1.8-1.8",
      ],
    ],
    [
      "hideColumns",
      [
        guide("M4 3v18M20 3v18"),
        tint("M10.8 3h2.4v18h-2.4Z"),
        "M10.8 3v18M13.2 3v18",
        "M5.5 12h3.3m-1.8-1.8 1.8 1.8-1.8 1.8",
        "M18.5 12h-3.3m1.8-1.8-1.8 1.8 1.8 1.8",
      ],
    ],
    [
      "unhideColumns",
      [
        guide("M4 3v18M20 3v18"),
        tint("M10.8 3h2.4v18h-2.4Z"),
        "M10.8 3v18M13.2 3v18",
        "M8.8 12H5.5m1.8-1.8L5.5 12l1.8 1.8",
        "M15.2 12h3.3m-1.8-1.8 1.8 1.8-1.8 1.8",
      ],
    ],
    // The frozen top row and first column, bounded by heavy lines inside a
    // dotted sheet outline; without the outline the heavy lines read as a T.
    [
      "freeze",
      [
        guide("M3 3h18v18H3Z"),
        tint("M3 3h18v5.5H3Z"),
        tint("M3 8.5h5.5V21H3Z"),
        bold("M3 8.5h18M8.5 8.5V21"),
      ],
    ],
    ["groupRows", ["M10 6h10M10 12h10M10 18h10", "M7.5 6H5v12h2.5", "M5 12H3"]],
    [
      "ungroupRows",
      ["M10 6h10M10 12h10M10 18h10", guide("M7.5 6H5v12h2.5"), "m2.5 10.5 3 3m0-3-3 3"],
    ],
    // Insert Cells… and Delete Cells…: one cell between the dotted rows, not
    // a whole row, with Insert's plus and Delete's cross.
    ["insertCells", [guide(ROW_GUIDES), tint(CELL_BOX), CELL_BOX, "M19 9.5v5M16.5 12h5"]],
    ["deleteCells", [guide(ROW_GUIDES), tint(CELL_BOX), CELL_BOX, "m16.5 9.5 5 5m0-5-5 5"]],
    // Format Cells…: a block of cells, the selected one tinted, and a pencil.
    // The block stops short of the pencil, so the two never cross.
    [
      "formatCells",
      [
        tint("M3 10V4.5A1.5 1.5 0 0 1 4.5 3H10v7Z"),
        "M10 17H4.5A1.5 1.5 0 0 1 3 15.5v-11A1.5 1.5 0 0 1 4.5 3h11A1.5 1.5 0 0 1 17 4.5V10",
        "M3 10h14M10 3v14",
        "M18.5 12.5a1.77 1.77 0 0 1 2.5 2.5l-5.5 5.5-3.5 1 1-3.5Z",
      ],
    ],
    // Auto Fill Options: the source cell, tinted, with its fill handle, the
    // filled cells below it dotted, and the menu's arrow.
    [
      "autoFillOptions",
      [
        tint("M4 3.5h9v5H4Z"),
        "M4 3.5h9v5H4Z",
        guide("M4 8.5v11h9v-11M4 14h9"),
        bold("M13 8.5h.01"),
        "m15.5 16 2.5 2.5 2.5-2.5",
      ],
    ],
    // Insert and Delete for columns: Insert's and Delete's rows stood upright,
    // so Insert Columns and Delete Columns differ from the row commands.
    [
      "insertColumns",
      [
        guide("M3 4v16M14 4v16"),
        tint("M6.5 4h4v16h-4Z"),
        "M6.5 4v16M10.5 4v16",
        "M19 9.5v5M16.5 12h5",
      ],
    ],
    [
      "deleteColumns",
      [
        guide("M3 4v16M14 4v16"),
        tint("M6.5 4h4v16h-4Z"),
        "M6.5 4v16M10.5 4v16",
        "m16.5 9.5 5 5m0-5-5 5",
      ],
    ],
  ],
  // Sorting and filtering.
  [
    [
      "sortAsc",
      ["M6 4v16m-3-3 3 3 3-3", "M12.5 11 15 4.5l2.5 6.5M13.3 9h3.4", "M12.5 13.5h5l-5 6h5"],
    ],
    [
      "sortDesc",
      ["M6 4v16m-3-3 3 3 3-3", "M12.5 4.5h5l-5 6h5", "M12.5 20 15 13.5l2.5 6.5M13.3 18h3.4"],
    ],
    // Sort & Filter: the sort arrow beside a funnel, so the menu's glyph is
    // not the same as its Filter item's.
    ["sortFilter", ["M6 4v16m-3-3 3 3 3-3", "M10 5h11l-4.25 5v6.5l-2.5 1.25V10Z"]],
    ["clearFilter", [SMALL_FUNNEL, "m15.5 14.5 5 5m0-5-5 5"]],
    // Custom Sort: sort levels of falling length beside the sort arrow.
    ["sortCustom", ["M18 4v16m-3-3 3 3 3-3", "M3 6h10M3 12h7.5M3 18h5"]],
    // Sort view only: an eye over a sort arrow; the cells stay where they are.
    [
      "sortView",
      [
        "M2.5 9.5S5.5 4.5 10 4.5s7.5 5 7.5 5-3 5-7.5 5-7.5-5-7.5-5Z",
        "M12 9.5a2 2 0 1 1-4 0 2 2 0 0 1 4 0Z",
        "M19.5 13v8m-2.5-2.5 2.5 2.5 2.5-2.5",
      ],
    ],
    // Data › Filter turns the header buttons on and off.
    ["filter", [FUNNEL]],
    // Reapply: the funnel with a turning arrow beside it.
    ["reapplyFilter", [SMALL_FUNNEL, "M21 16.5a3.5 3.5 0 1 1-1.03-2.47", "M20.5 11.5v2.6h-2.6"]],
    // An AutoFilter header cell's button, drawn to fill the button's square:
    // a chevron, and a funnel beside it once the column is filtered, as in Excel.
    ["filterArrow", ["m7.5 10 4.5 4.5 4.5-4.5"]],
    ["filterActive", ["M4.5 6.5H13l-3.15 4v5l-2.2 1.1v-6.1Z", "m15 11 2.25 2.25L19.5 11"]],
    // Hide Selected Items: the funnel with a minus, the items it takes out.
    ["pivotHideItems", [SMALL_FUNNEL, "M16.5 17h5"]],
    // Expand and Collapse: Excel's +/- button, a box with a plus or a
    // minus. The grid draws the same glyphs as a pivot item's button.
    ["pivotExpand", [frame(4, 4, 16, 16), "M8 12h8M12 8v8"]],
    ["pivotCollapse", [frame(4, 4, 16, 16), "M8 12h8"]],
    // Expand and Collapse Entire Field: a button on each of the field's
    // items, with the items' labels beside them.
    [
      "pivotExpandField",
      [frame(3, 3, 8, 8), "M5 7h4M7 5v4", frame(3, 13, 8, 8), "M5 17h4M7 15v4", "M14 7h7M14 17h7"],
    ],
    [
      "pivotCollapseField",
      [frame(3, 3, 8, 8), "M5 7h4", frame(3, 13, 8, 8), "M5 17h4", "M14 7h7M14 17h7"],
    ],
    // Data › Measures › Hierarchies (the data model's rows are full): three levels,
    // each a bar under its parent's elbow, the outermost tinted, as Year
    // holds Quarter and Quarter holds Month.
    [
      "hierarchy",
      [
        tint(frame(3, 3.5, 8, 4)),
        frame(3, 3.5, 8, 4),
        "M6 7.5V12h3M12 14v4.5h3",
        frame(9, 10, 8, 4),
        frame(15, 16.5, 6, 4),
      ],
    ],
  ],
  // Charts, one glyph per chart kind, and pivot tables.
  [
    ["chart", [AXES, tint(COLUMNS_FILL), COLUMNS]],
    ["chartColumn", [AXES, tint(COLUMNS_FILL), COLUMNS]],
    [
      "chartBar",
      [
        AXES,
        tint("M4 6h9v2.5H4ZM4 10.75h13v2.5H4ZM4 15.5h6V18H4Z"),
        "M4 6h9v2.5H4M4 10.75h13v2.5H4M4 15.5h6V18H4",
      ],
    ],
    ["chartLine", [AXES, "m7 15.5 4-5 3.5 3L19 7"]],
    ["chartArea", [AXES, tint("M4 20v-5l4.5-5 4 3.5L20 8v12Z"), "m4 15 4.5-5 4 3.5L20 8"]],
    ["chartPie", [PIE, tint("M12 4a8 8 0 0 1 8 8h-8Z"), "M12 4v8h8"]],
    [
      "chartDoughnut",
      [
        PIE,
        "M15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 0 1 7 0Z",
        tint("M12 4a8 8 0 0 1 8 8h-4.5A3.5 3.5 0 0 0 12 8.5Z"),
        "M12 4v4.5M15.5 12H20",
      ],
    ],
    // Round dots: a zero-length bold stroke draws a disc, like the decimal point.
    ["chartScatter", [AXES, bold("M8 15.5h.01M11 11.5h.01M14 13.5h.01M16.5 8.5h.01M19 10.5h.01")]],
    // A table whose header row and column turn: the tint marks the headers,
    // and the bent arrow is the turn. One head stays legible at ribbon size.
    [
      "pivotTable",
      [
        tint("M9 4h11v5H9ZM4 9h5v11H4Z"),
        "M4 4h16v16H4Z",
        "M4 9h16M9 4v16",
        "M17 11.5V13a4 4 0 0 1-4 4h-1.5",
        "m13.5 15-2 2 2 2",
      ],
    ],
    // PivotChart: the chart's columns with the pivot's turning arrow where the
    // third column would be, so it differs from Chart beside it.
    [
      "pivotChart",
      [
        AXES,
        tint("M7 13h2.5v7H7ZM11.5 9H14v11h-2.5Z"),
        "M7 20v-7h2.5v7M11.5 20V9H14v11",
        "M14.5 4H17a2.5 2.5 0 0 1 2.5 2.5V9",
        "m17.5 7 2 2 2-2",
      ],
    ],
    // Table: Excel's styled table, a tinted header row over two body rows.
    // Fewer lines than PivotTable beside it, so it stays open at 16 px.
    [
      "table",
      [
        tint("M4 9V5.5A1.5 1.5 0 0 1 5.5 4h13A1.5 1.5 0 0 1 20 5.5V9Z"),
        frame(4, 4, 16, 16),
        "M4 9h16M4 14.5h16M12 4v16",
      ],
    ],
    // Format as Table: a small table under a paint roller, the style it lays on.
    [
      "formatAsTable",
      [
        tint("M3 14v-2.5A1.5 1.5 0 0 1 4.5 10h8a1.5 1.5 0 0 1 1.5 1.5V14Z"),
        frame(3, 10, 11, 11),
        "M3 14h11M3 17.5h11M8.5 10v11",
        frame(12, 3, 9, 4),
        "M21 5h.5V9H17v2",
      ],
    ],
    // Resize Table: the table with an arrow out of its corner.
    [
      "resizeTable",
      [
        tint("M3 7.5V4.5A1.5 1.5 0 0 1 4.5 3h9A1.5 1.5 0 0 1 15 4.5v3Z"),
        frame(3, 3, 12, 12),
        "M3 7.5h12M9 3v12",
        "m15.5 15.5 5 5m0-4v4h-4",
      ],
    ],
    // Show Details: the pivot's grid, and an arrow from it down to the
    // source rows it lists on a new sheet.
    [
      "pivotShowDetails",
      [
        tint("M3 6.5V4.5A1.5 1.5 0 0 1 4.5 3h7A1.5 1.5 0 0 1 13 4.5v2Z"),
        frame(3, 3, 10, 9),
        "M3 6.5h10M7 6.5V12",
        "M8 12v6.5h3.5m-2-2 2 2-2 2",
        "M14.5 14.5h6.5M14.5 18.5h6.5",
      ],
    ],
    // Field Settings and Value Field Settings: a field list's chip over two
    // sliders, the settings it opens.
    [
      "pivotFieldSettings",
      [
        tint(frame(3, 4, 18, 6)),
        frame(3, 4, 18, 6),
        "M6 7h7",
        "M3 15.5h18M3 19.5h18",
        bold("M8 15.5h.01M16 19.5h.01"),
      ],
    ],
    // Remove "Field": the field's chip with Delete's cross.
    [
      "pivotRemoveField",
      [tint(frame(3, 9, 11, 6)), frame(3, 9, 11, 6), "M6 12h5", "m16.5 9.5 5 5m0-5-5 5"],
    ],
  ],
  // Formulas: functions, names and formula help.
  [
    // Excel's fx: an f with a crossbar beside an x.
    [
      "insertFunction",
      ["M13 4h-1.5A2.5 2.5 0 0 0 9 6.5V20", "M5.5 10H12", "m13.5 11 6.5 8.5m0-8.5-6.5 8.5"],
    ],
    // A name tag with the name written on it.
    [
      "defineName",
      [
        "M3.5 7.5A1.5 1.5 0 0 1 5 6h10.3a1.5 1.5 0 0 1 1.1.5l4 4.5a1.5 1.5 0 0 1 0 2l-4 4.5a1.5 1.5 0 0 1-1.1.5H5a1.5 1.5 0 0 1-1.5-1.5Z",
        "M7 12h6",
      ],
    ],
    // A list of names beside their references: the tint marks the name column.
    [
      "nameManager",
      [
        tint("M10.5 4v16h-5A1.5 1.5 0 0 1 4 18.5v-13A1.5 1.5 0 0 1 5.5 4Z"),
        frame(4, 4, 16, 16),
        "M10.5 4v16",
        "M13.5 8.5h3.5M13.5 12h3.5M13.5 15.5h3.5",
      ],
    ],
    // A question in a speech bubble: the formula explained in words.
    [
      "explainFormula",
      [
        "M5.5 3.5h13A1.5 1.5 0 0 1 20 5v10.5a1.5 1.5 0 0 1-1.5 1.5H11l-4 3.5V17H5.5A1.5 1.5 0 0 1 4 15.5V5a1.5 1.5 0 0 1 1.5-1.5Z",
        "M9.5 8.5a2.5 2.5 0 1 1 3.4 2.3c-.5.2-.9.7-.9 1.2v.5",
        bold("M12 14.6h.01"),
      ],
    ],
    // Conditional Formatting (the tables and styles row is full): a table
    // whose cells a rule tinted. Its submenus: a tinted cell with Greater
    // Than's sign, a list with its top row tinted and an arrow up, bars
    // from an axis, a column of cells in shades, icons beside rows, and the
    // tinted table with Delete's cross.
    [
      "conditionalFormatting",
      [tint("M4 4h8v5.3H4ZM12 14.6h8V20h-8Z"), frame(4, 4, 16, 16), "M4 9.3h16M4 14.6h16M12 4v16"],
    ],
    [
      "highlightCellsRules",
      [tint(frame(3, 6, 18, 12)), frame(3, 6, 18, 12), "m10 9.5 4 2.5-4 2.5"],
    ],
    [
      "topBottomRules",
      [
        tint("M3 4h11v4H3Z"),
        "M3 4h11v4H3ZM3 12h11M3 16h11M3 20h11",
        "M18.5 20V5m-2.5 2.5 2.5-2.5 2.5 2.5",
      ],
    ],
    [
      "dataBars",
      [
        tint("M4 5h14v3.5H4ZM4 10.25h9v3.5H4ZM4 15.5h5v3.5H4Z"),
        "M4 3v18",
        "M4 5h14v3.5H4ZM4 10.25h9v3.5H4ZM4 15.5h5v3.5H4Z",
      ],
    ],
    [
      "colorScales",
      [tint("M7 3h10v12H7Z"), tint("M7 3h10v6H7Z"), frame(7, 3, 10, 18), "M7 9h10M7 15h10"],
    ],
    [
      "iconSets",
      [
        "M6 8V3.5m-2 2 2-2 2 2",
        "M8 12a2 2 0 1 1-4 0 2 2 0 0 1 4 0Z",
        "M6 16v4.5m-2-2 2 2 2-2",
        "M11 5.5h9M11 12h9M11 18.5h9",
      ],
    ],
    [
      "clearRules",
      [tint(frame(3, 3, 13, 13)), frame(3, 3, 13, 13), "M3 9.5h13M9.5 3v13", "m15 15 6 6m0-6-6 6"],
    ],
    // New Rule: the tinted table with a plus; Manage Rules: rules listed
    // beside the formats they draw.
    [
      "newRule",
      [
        tint(frame(3, 3, 13, 13)),
        frame(3, 3, 13, 13),
        "M3 9.5h13M9.5 3v13",
        "M18 14v7M14.5 17.5h7",
      ],
    ],
    [
      "manageRules",
      [
        tint("M3 4h4v4H3ZM3 10h4v4H3ZM3 16h4v4H3Z"),
        "M3 4h4v4H3ZM3 10h4v4H3ZM3 16h4v4H3Z",
        "M10 6h11M10 12h11M10 18h11",
      ],
    ],
    // PivotTable Analyze, continued (every pivot row is full). Calculated
    // Field: the pivot with an equals sign, a field made by a formula.
    // Group Field: Group's bracket around rows under a tinted field caption.
    ["pivotCalculatedField", [PIVOT_SMALL_GRID, "M15 16h6M15 19.5h6", "M8 17h4M10 15v4"]],
    [
      "pivotGroupField",
      [
        tint("M3 3h18v4H3Z"),
        "M3 3h18v4H3Z",
        "M11 10.5h10M11 14.5h10M11 18.5h10",
        "M8.5 10.5H6v8h2.5M6 14.5H3.5",
      ],
    ],
    // Data › Measures › Calculated Columns: a table whose tinted last column holds a
    // formula's `=`, as a calculated column is the formula of each row.
    [
      "calculatedColumn",
      [tint("M14 9h6v11h-6Z"), "M4 4h16v16H4ZM4 9h16M14 4v16", "M15.5 13h3M15.5 16h3"],
    ],
  ],
  // Data sources, links and the data model.
  [
    // A data source with an arrow into the sheet.
    [
      "getData",
      [
        "M4 6c0-1.4 2.7-2.5 6-2.5s6 1.1 6 2.5-2.7 2.5-6 2.5S4 7.4 4 6Z",
        "M4 6v11c0 1.4 2.7 2.5 6 2.5M16 6v5.5",
        "M4 11.5c0 1.4 2.7 2.5 6 2.5",
        "M18.5 13v7.5m-3-3 3 3 3-3",
      ],
    ],
    [
      "refreshAll",
      ["M5 12a7 7 0 0 1 13.06-3.5", "M18 4.5v4h-4", "M19 12a7 7 0 0 1-13.06 3.5", "M6 19.5v-4h4"],
    ],
    // A query is a source and a list of steps; the tint marks the output table.
    [
      "queries",
      [
        frame(6.5, 2.5, 11, 4.5),
        frame(6.5, 9.75, 11, 4.5),
        tint(frame(6.5, 17, 11, 4.5)),
        frame(6.5, 17, 11, 4.5),
        "M12 7v2.75M12 14.25V17",
      ],
    ],
    // A sheet with an arrow out of it: cells that read another workbook.
    [
      "editLinks",
      [
        "M10 5H5.5A1.5 1.5 0 0 0 4 6.5v12A1.5 1.5 0 0 0 5.5 20h12a1.5 1.5 0 0 0 1.5-1.5V14",
        "M14 4h6v6M20 4l-8.5 8.5",
      ],
    ],
    // Two tables, header rows tinted, joined by one key.
    [
      "relationships",
      [
        tint("M3 6V4.5A1.5 1.5 0 0 1 4.5 3h5A1.5 1.5 0 0 1 11 4.5V6Z"),
        tint("M13 16v-1.5a1.5 1.5 0 0 1 1.5-1.5h5a1.5 1.5 0 0 1 1.5 1.5V16Z"),
        frame(3, 3, 8, 8),
        frame(13, 13, 8, 8),
        "M3 6h8M13 16h8",
        "M7 11v6h6",
      ],
    ],
    // A cube: the model that holds the related tables.
    [
      "dataModel",
      [
        tint("M12 3 20 7.5 12 12 4 7.5Z"),
        "M12 3 20 7.5v9L12 21l-8-4.5v-9Z",
        "M4 7.5 12 12l8-4.5M12 12v9",
      ],
    ],
    // A calculator: a calculation saved once and reused.
    [
      "measure",
      [
        frame(5, 3, 14, 18),
        tint("M8 6h8v3.5H8Z"),
        "M8 6h8v3.5H8Z",
        bold("M9.5 13.5h.01M14.5 13.5h.01M9.5 17.5h.01M14.5 17.5h.01"),
      ],
    ],
    // A cell with a check mark, and a no-entry sign: Data Validation keeps
    // the values a cell takes, as Excel's glyph shows.
    [
      "dataValidation",
      [
        tint(frame(3, 4, 12, 9)),
        frame(3, 4, 12, 9),
        "m6 8.5 2 2 3.5-3.5",
        "M21 17a3.5 3.5 0 1 1-7 0 3.5 3.5 0 0 1 7 0Z",
        "m15 19.5 5-5",
      ],
    ],
    // PivotTable Analyze › Refresh: Refresh All's arrow alone.
    ["refreshPivot", ["M12 19a7 7 0 0 1-7-7 7 7 0 0 1 13.06-3.5", "M18 4.5v4h-4"]],
    // Change Data Source: a data source and the swap that changes it.
    [
      "changeDataSource",
      [
        "M3 6c0-1.4 2.5-2.5 5.5-2.5S14 4.6 14 6s-2.5 2.5-5.5 2.5S3 7.4 3 6Z",
        "M3 6v12c0 1.4 2.5 2.5 5.5 2.5S14 19.4 14 18V6M3 12c0 1.4 2.5 2.5 5.5 2.5S14 13.4 14 12",
        "M16 9h5.5m-2-2 2 2-2 2M21.5 16H16m2-2-2 2 2 2",
      ],
    ],
    // Design › Report Layout, continued: outline form gives each field its
    // own column and each item its own row; Repeat All Item Labels fills the
    // outer column, Do Not Repeat leaves its repeats dotted.
    ["pivotOutlineForm", ["M4 4h16v16H4ZM9 4v16M14 4v16", "M5.5 7.5h2M10.5 11h2M15.5 14.5h3"]],
    [
      "pivotRepeatLabels",
      [
        "M4 4h16v16H4ZM10 4v16",
        "M5.5 7.5h3M5.5 11h3M5.5 14.5h3",
        "M11.5 7.5h6M11.5 11h6M11.5 14.5h6",
      ],
    ],
    [
      "pivotNoRepeatLabels",
      [
        "M4 4h16v16H4ZM10 4v16",
        "M5.5 7.5h3",
        guide("M5.5 11h3M5.5 14.5h3"),
        "M11.5 7.5h6M11.5 11h6M11.5 14.5h6",
      ],
    ],
    // Design › Blank Rows: Subtotals' two groups with a tinted blank line
    // between them, or closed up with the removed line dotted below.
    ["pivotBlankRows", [tint("M4 11h16v3H4Z"), "M4 4.5h16M8 8h12M4 17h16M8 20.5h12"]],
    ["pivotNoBlankRows", ["M4 4.5h16M8 8h12M4 11.5h16M8 15h12", guide("M4 19h16")]],
    // Analyze › Field Headers: the pivot with its header row tinted.
    ["pivotFieldHeaders", [tint("M4 4h16v5H4Z"), PIVOT_GRID, "M6 6.5h6"]],
  ],
  // Dashboards and version history.
  [
    // Tiles of different sizes on one sheet.
    [
      "dashboard",
      [
        frame(4, 4, 7, 9),
        tint(frame(13, 4, 7, 5)),
        frame(13, 4, 7, 5),
        frame(13, 11, 7, 9),
        frame(4, 15, 7, 5),
      ],
    ],
    // A filter panel: a header and its item buttons, the chosen one tinted.
    [
      "slicer",
      [
        frame(3.5, 3, 17, 18),
        "M3.5 7.5h17",
        tint(frame(6.5, 10, 11, 3.5)),
        frame(6.5, 10, 11, 3.5),
        frame(6.5, 15.5, 11, 3.5),
      ],
    ],
    // A card with one figure's rising trend.
    ["kpiCard", [frame(3, 5, 18, 14), "m7 15 3.5-3.5 2.5 2.5L17 9.5", "M14 9.5h3v3"]],
    // A clock with an arrow that turns back.
    [
      "versionHistory",
      ["M4.5 12A7.5 7.5 0 1 0 6.7 6.7L4.5 8.9", "M4.5 5.5v3.4h3.4", "M12 8v4l2.5 2.5"],
    ],
    // A bookmark with a plus: save this point in the history.
    [
      "saveVersion",
      ["M6.5 3h11A1.5 1.5 0 0 1 19 4.5V21l-7-4.5L5 21V4.5A1.5 1.5 0 0 1 6.5 3Z", "M12 7v6M9 10h6"],
    ],
    // Chart Design and the chart's own buttons, beside the dashboard's
    // objects as the chart row is full: Add Chart Element, Quick Layout,
    // Change Colors, Chart Styles, the Chart Elements button and Format
    // Chart Area.
    // Two columns on the axes, and the plus of Insert at the top right.
    [
      "chartAddElement",
      [
        AXES,
        tint("M7 13h2.5v7H7ZM11.5 10H14v10h-2.5Z"),
        "M7 20v-7h2.5v7M11.5 20V10H14v10",
        "M18.5 3.5v5M16 6h5",
      ],
    ],
    // The chart frame laid out: a title bar, columns and a legend block.
    [
      "chartQuickLayout",
      [
        frame(3.5, 3.5, 17, 17),
        tint("M6 6h12v2.5H6Z"),
        "M6 6h12v2.5H6Z",
        "M7 18v-4M10 18v-6",
        tint("M14 12h4v6h-4Z"),
        "M14 12h4v6h-4Z",
      ],
    ],
    // Three plain columns and a colour droplet: recolour the series.
    [
      "chartChangeColors",
      [
        AXES,
        "M6.5 20v-5h2v5M10 20v-8h2v8M13.5 20v-6h2v6",
        "M19 4s-2.5 2.9-2.5 4.6a2.5 2.5 0 0 0 5 0C21.5 6.9 19 4 19 4Z",
      ],
    ],
    // Columns and the brush that restyles them.
    [
      "chartStyles",
      [
        AXES,
        "M7 20v-5h2.5v5M11.5 20v-4H14v4",
        "m15.5 9.5 5-5",
        tint("M13 12a1.8 1.8 0 0 1 0-2.5l1.25-1.25 2.5 2.5L15.5 12A1.8 1.8 0 0 1 13 12Z"),
        "M13 12a1.8 1.8 0 0 1 0-2.5l1.25-1.25 2.5 2.5L15.5 12A1.8 1.8 0 0 1 13 12Z",
      ],
    ],
    // Excel's Chart Elements button: a plus in a rounded frame.
    ["chartElements", [frame(4, 4, 16, 16), "M12 8v8M8 12h8"]],
    // The chart's frame with its columns and a selection handle at the
    // corner: format the whole chart area.
    [
      "formatChartArea",
      [frame(3.5, 3.5, 15, 15), "M7.5 15v-3M11 15V8M14.5 15v-5", "M16.5 16.5h4v4h-4Z"],
    ],
    // A timeline: a band under its header, its selected span tinted, with
    // the selection handles at the ends of the span.
    [
      "timeline",
      [
        frame(2.5, 5, 19, 14),
        "M2.5 9.5h19",
        tint("M8 12.5h7v3.5H8Z"),
        "M8 12.5h7v3.5H8Z",
        bold("M5 14.25h.01M18.5 14.25h.01"),
      ],
    ],
    // Multi-Select: a list with two items ticked and one left out.
    [
      "multiSelect",
      [
        "m3.5 6.5 1.5 1.5 3-3M11 6.5h9.5",
        "m3.5 12 1.5 1.5 3-3M11 12h9.5",
        frame(3.5, 16, 4.5, 4.5),
        "M11 18.25h9.5",
      ],
    ],
    // Report Connections: a slicer wired to the two PivotTables it filters.
    [
      "reportConnections",
      [
        frame(2.5, 4, 7.5, 16),
        "M2.5 8h7.5",
        "M10 12h2.5M12.5 7v10M12.5 7H14M12.5 17H14",
        tint(frame(14, 4.5, 7, 5)),
        frame(14, 4.5, 7, 5),
        frame(14, 14.5, 7, 5),
      ],
    ],
    // Slicer Settings: the slicer beside a slider, the sign of its options.
    [
      "slicerSettings",
      [
        frame(2.5, 3, 12, 18),
        "M2.5 7h12",
        frame(5, 10, 7, 3),
        "M18.5 3.5v17",
        bold("M17 9h3M17 15.5h3"),
      ],
    ],
    // Filter Connections: a slicer, its chosen item tinted, hooked onto two
    // chain links, the PivotTable's links to the slicers that filter it.
    [
      "filterConnections",
      [
        frame(2.5, 3, 10, 18),
        "M2.5 7.5h10",
        tint(frame(5, 10, 5, 3)),
        frame(5, 10, 5, 3),
        "M12.5 15.5h3",
        "M15.5 5.5a2.5 2.5 0 0 1 5 0v5a2.5 2.5 0 0 1-5 0Z",
        "M15.5 12.5a2.5 2.5 0 0 1 5 0v6a2.5 2.5 0 0 1-5 0Z",
      ],
    ],
  ],
  // The File tab: import and options; then chart types, as the chart row is full.
  [
    ["importXlsx", [DOCUMENT, DOCUMENT_FOLD, "M2 12h10m-3-3 3 3-3 3", "M9 18h6"]],
    ["settings", [gear(8, 9, 6.6), "M14.8 12a2.8 2.8 0 1 1-5.6 0 2.8 2.8 0 0 1 5.6 0Z"]],
    // A keyboard: two rows of keys over the space bar.
    [
      "keyboardShortcuts",
      [frame(2.5, 6, 19, 12), bold("M6.5 10h.01M10 10h.01M14 10h.01M17.5 10h.01"), "M7.5 14h9"],
    ],
    // Chart types, continued here as the chart row is full: the Stacked and
    // 100% Stacked types of each cartesian kind. Each stacks a tinted first
    // series under an outlined second; 100% runs every stack to one height.
    [
      "chartColumnStacked",
      [
        AXES,
        tint("M7 16h2.5v4H7ZM11.5 13H14v7h-2.5ZM16 15h2.5v5H16Z"),
        COLUMNS,
        "M7 16h2.5M11.5 13H14M16 15h2.5",
      ],
    ],
    [
      "chartColumnPercent",
      [
        AXES,
        tint("M7 13h2.5v7H7ZM11.5 10H14v10h-2.5ZM16 15h2.5v5H16Z"),
        "M7 20V6h2.5v14M11.5 20V6H14v14M16 20V6h2.5v14",
        "M7 13h2.5M11.5 10H14M16 15h2.5",
      ],
    ],
    [
      "chartBarStacked",
      [
        AXES,
        tint("M4 6h4v2.5H4ZM4 10.75h7v2.5H4ZM4 15.5h3V18H4Z"),
        "M4 6h9v2.5H4M4 10.75h14v2.5H4M4 15.5h6V18H4",
        "M8 6v2.5M11 10.75v2.5M7 15.5V18",
      ],
    ],
    [
      "chartBarPercent",
      [
        AXES,
        tint("M4 6h7v2.5H4ZM4 10.75h10v2.5H4ZM4 15.5h5V18H4Z"),
        "M4 6h15v2.5H4M4 10.75h15v2.5H4M4 15.5h15V18H4",
        "M11 6v2.5M14 10.75v2.5M9 15.5V18",
      ],
    ],
    ["chartLineStacked", [AXES, "m7 17 4-3 3.5 1.5L19 12", "m7 12 4-4.5 3.5 2L19 6"]],
    ["chartLinePercent", [AXES, "m7 15 4-3 3.5 2L19 10", "M7 6h12"]],
    [
      "chartAreaStacked",
      [AXES, tint("M4 20v-4l5-3 4 2 7-4v9Z"), "m4 16 5-3 4 2 7-4", "M4 16v-5l5-4 4 2 7-3v5"],
    ],
    [
      "chartAreaPercent",
      [AXES, tint("M4 20v-7l5-3 4 3 7-4v11Z"), "m4 13 5-3 4 3 7-4", "M4 13V5h16v4"],
    ],
    // Insert › Combo Chart: Clustered Column - Line runs a line over the
    // columns; on Secondary Axis adds the axis at the right; Stacked Area -
    // Clustered Column stands outlined columns in a tinted area; Custom
    // Combination mixes all three kinds.
    [
      "chartComboColumnLine",
      [
        AXES,
        tint("M7 14h2.5v6H7ZM11.5 11H14v9h-2.5ZM16 15h2.5v5H16Z"),
        "M7 20v-6h2.5v6M11.5 20v-9H14v9M16 20v-5h2.5v5",
        "m5.5 10 6-4.5 5 3L20 5",
      ],
    ],
    [
      "chartComboColumnLineSecondary",
      [
        AXES,
        "M20 4v16",
        tint("M6.5 14H9v6H6.5ZM11 11h2.5v9H11Z"),
        "M6.5 20v-6H9v6M11 20v-9h2.5v9",
        "m5.5 10 5-4 5 3 2.5-2",
      ],
    ],
    [
      "chartComboAreaColumn",
      [
        AXES,
        tint("M4 20v-8l5-3 4 3 7-5v13Z"),
        "m4 12 5-3 4 3 7-5",
        "M7 20v-5h2.5v5M15 20v-7h2.5v7",
      ],
    ],
    [
      "chartComboCustom",
      [
        AXES,
        tint("M4 20v-4l6-2 10 1v5Z"),
        "m4 16 6-2 10 1",
        "M12 20v-9h2.5v9",
        "m5.5 9 5-3.5 4 2L20 5",
      ],
    ],
    // Import CSV: Import XLSX's arrow above the lines of Export CSV.
    ["importCsv", [DOCUMENT, DOCUMENT_FOLD, "M2 11h10m-3-3 3 3-3 3", "M8 15.5h7M8 18.5h4"]],
  ],
  // Sheets: the tab menu. Tabs hang from the sheet's edge, as in the tab bar.
  [
    // Insert: a new tab, tinted, and Insert's plus.
    [
      "insertSheet",
      [TAB_EDGE, tint(`${tab(4, 9.5, 17)}Z`), tab(4, 9.5, 17), "M18.5 9.5v5M16 12h5"],
    ],
    // Move or Copy…: a tab, an empty place for it, and the arrow between.
    [
      "moveCopySheet",
      [
        TAB_EDGE,
        tint(`${tab(3.5, 7, 13)}Z`),
        tab(3.5, 7, 13),
        guide(tab(13.5, 7, 13)),
        "M6.5 18h11m-2.5-2.5 2.5 2.5-2.5 2.5",
      ],
    ],
    // Tab Color…: a tab with its colour bar under the name, as the tab bar shows it.
    [
      "tabColor",
      [
        TAB_EDGE,
        tint("M4 14h16v3.5a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 17.5Z"),
        tab(4, 16, 19),
        "M8 9.5h8",
        "M4 14h16",
      ],
    ],
    // Rename: a tab with its name, and Format Cells' pencil.
    [
      "renameSheet",
      [
        TAB_EDGE,
        tab(3.5, 11, 15),
        "M6.5 9.5h5",
        "M18.5 12.5a1.77 1.77 0 0 1 2.5 2.5l-5.5 5.5-3.5 1 1-3.5Z",
      ],
    ],
    // Hide and Unhide: the tab goes up into the sheet's edge, dotted, or comes
    // back down out of it, as Hide Rows' and Unhide Rows' arrows close and open.
    [
      "hideSheet",
      [
        TAB_EDGE,
        tint(`${tab(3.5, 9, 17)}Z`),
        guide(tab(3.5, 9, 17)),
        "M17 19V9m-2.5 2.5 2.5-2.5 2.5 2.5",
      ],
    ],
    [
      "unhideSheet",
      [TAB_EDGE, tint(`${tab(3.5, 9, 17)}Z`), tab(3.5, 9, 17), "M17 9v10m-2.5-2.5 2.5 2.5 2.5-2.5"],
    ],
    // Delete: Insert's tab with Delete's cross.
    [
      "deleteSheet",
      [TAB_EDGE, tint(`${tab(4, 9.5, 17)}Z`), tab(4, 9.5, 17), "m16 9.5 5 5m0-5-5 5"],
    ],
    // Move Up and Move Down, for an entry of an ordered list such as a
    // hierarchy's levels: the entry's tinted row and an arrow beside it.
    ["moveUp", [tint(frame(3, 9, 10, 6)), frame(3, 9, 10, 6), "M18 19V5m-3 3 3-3 3 3"]],
    ["moveDown", [tint(frame(3, 9, 10, 6)), frame(3, 9, 10, 6), "M18 5v14m-3-3 3 3 3-3"]],
    // A picture's menu, here beside the tab menu's Move and Delete as the
    // Find and pictures row is full. Edit Alt Text…: the picture, small, with
    // the lines of text that describe it.
    [
      "altText",
      [
        tint("M3.5 10.5l3-3 2.5 2.5 1.5-1.5 3 3V12h-10Z"),
        frame(3, 3, 11, 9),
        "m3.5 10.5 3-3 2.5 2.5 1.5-1.5 3 3",
        "M17 5.5h4M17 9.5h4M3 15.5h18M3 19.5h12",
      ],
    ],
    // Bring to Front and Send to Back: two overlapping frames, the one that
    // moves tinted, drawn whole on top or cut by the other at the back.
    ["bringToFront", [guide(frame(3, 3, 12, 12)), tint(frame(9, 9, 12, 12)), frame(9, 9, 12, 12)]],
    [
      "sendToBack",
      [
        tint(frame(3, 3, 12, 12)),
        "M9 15H4.5A1.5 1.5 0 0 1 3 13.5v-9A1.5 1.5 0 0 1 4.5 3h9A1.5 1.5 0 0 1 15 4.5V9",
        frame(9, 9, 12, 12),
      ],
    ],
    // Delete Picture: the picture with Delete's cross at its corner.
    [
      "deletePicture",
      [
        tint(frame(3, 5, 13, 11)),
        frame(3, 5, 13, 11),
        "m4 14 3.5-3.5 3 3 2-2",
        "m16.5 15.5 5 5m0-5-5 5",
      ],
    ],
    // Move Columns Left and Right: Move Up and Move Down, for a column.
    ["moveLeft", [tint(frame(9, 3, 6, 10)), frame(9, 3, 6, 10), "M19 18H5m3-3-3 3 3 3"]],
    ["moveRight", [tint(frame(9, 3, 6, 10)), frame(9, 3, 6, 10), "M5 18h14m-3-3 3 3-3 3"]],
  ],
  // Paste's options, continued (the clipboard row is full). Paste into
  // visible rows only: two shown rows on the board, the hidden row between
  // them dotted. Then PivotTable Analyze and Design, continued (the chart
  // and pivot row is full): the pivot is PivotTable's square with its header
  // row and label column. Grand Totals tints the totals it shows; Subtotals
  // draws two groups, their items indented and each subtotal bold where it
  // goes; Report Layout draws the label columns.
  [
    [
      "pasteVisibleRows",
      [PASTE_BOARD, PASTE_CLIP, "M14 13h7.5", guide("M14 16.5h7.5"), "M14 20h7.5"],
    ],
    // Options: the pivot beside Settings' gear.
    ["pivotTableOptions", [PIVOT_SMALL_GRID, gear(6, 4.3, 3.1, 17, 17), GEAR_HOLE]],
    // Clear All: the pivot dotted, with Delete's cross.
    ["clearPivot", [guide(PIVOT_SMALL_GRID), "m16 16 5 5m0-5-5 5"]],
    // Move PivotTable: the old place dotted, the pivot in its new place.
    [
      "movePivot",
      [guide("M3 3h10v10H3Z"), tint("M11 11h10v3.5H11Z"), "M11 11h10v10H11ZM11 14.5h10"],
    ],
    // Field List: the pane beside the sheet, with its fields.
    ["pivotFieldList", [frame(3, 3, 18, 18), "M13 3v18", "M15.5 7.5h3M15.5 11h3M15.5 14.5h3"]],
    ["pivotSubtotalsOff", ["M4 5h16M8 9.5h12M4 14h16M8 18.5h12"]],
    ["pivotSubtotalsTop", [bold("M4 5h16M4 14h16"), "M8 9.5h12M8 18.5h12"]],
    ["pivotSubtotalsBottom", ["M8 5h12M8 14h12", bold("M4 9.5h16M4 18.5h16")]],
    ["pivotGrandTotalsOff", [PIVOT_GRID, guide("M4 15.5h16M15.5 4v16")]],
    [
      "pivotGrandTotalsOn",
      [tint("M4 15.5h16V20H4ZM15.5 4H20v11.5h-4.5Z"), PIVOT_GRID, "M4 15.5h16M15.5 4v16"],
    ],
    ["pivotGrandTotalsRows", [tint("M15.5 4H20v16h-4.5Z"), PIVOT_GRID, "M15.5 4v16"]],
    ["pivotGrandTotalsColumns", [tint("M4 15.5h16V20H4Z"), PIVOT_GRID, "M4 15.5h16"]],
    // Compact form: one label column, inner items indented; tabular: one column per field.
    ["pivotCompactForm", ["M4 4h16v16H4ZM12 4v16", "M6 7.5h4M7.5 11h3M7.5 14.5h3"]],
    ["pivotTabularForm", ["M4 4h16v16H4ZM9 4v16M14 4v16", "M5.5 7.5h2M10.5 11h2M10.5 14.5h2"]],
    // PivotTable Styles: Format as Table's roller over a small pivot.
    [
      "pivotStyles",
      [
        tint("M3 10h11v3.5H3ZM3 13.5h3.5V21H3Z"),
        "M3 10h11v11H3ZM3 13.5h11M6.5 10v11",
        frame(12, 3, 9, 4),
        "M21 5h.5V9H17v2",
      ],
    ],
    // Recommended PivotTables: the pivot with a star, the pick made for you.
    [
      "recommendedPivots",
      [PIVOT_SMALL_GRID, "M17 12.5l1.3 2.7 3 .4-2.2 2 .6 2.9-2.7-1.5-2.7 1.5.6-2.9-2.2-2 3-.4Z"],
    ],
  ],
  // Find and Replace: the bar's buttons. Previous and Next are the arrows the
  // matches step by; Find All lists them; Replace carries the top line of
  // text down to the bottom one; Close is Delete's cross, drawn large. Then
  // chart types, continued here as the chart rows are full: Insert › Radar's
  // types draw a series's shape in the dotted hexagon web of Excel's radar
  // gridlines; with markers at its points, or the shape filled.
  [
    ["findPrevious", ["M12 19.5v-15m-3 3 3-3 3 3"]],
    ["findNext", ["M12 4.5v15m-3-3 3 3 3-3"]],
    ["findAll", [bold("M5 7h.01M5 12h.01M5 17h.01"), "M9 7h10.5M9 12h10.5M9 17h10.5"]],
    ["replace", ["M3 6h9.5", "M3 18h9.5", "M14.5 6h1.5a2.5 2.5 0 0 1 2.5 2.5V18m-3-3 3 3 3-3"]],
    ["close", ["m6 6 12 12M18 6 6 18"]],
    ["chartRadar", [guide(RADAR_WEB), RADAR_SHAPE]],
    [
      "chartRadarMarkers",
      [
        guide(RADAR_WEB),
        RADAR_SHAPE,
        bold("M12 5h.01M17.2 9h.01M18.5 15.75h.01M12 16.5h.01M6.37 15.25h.01M7.24 9.25h.01"),
      ],
    ],
    ["chartRadarFilled", [guide(RADAR_WEB), tint(RADAR_SHAPE), RADAR_SHAPE]],
    // Notices: the kind of a grid notice (`grid.notify`), each a tinted shape
    // with its mark, in Close's row, which dismisses one. A circle for
    // information and success, the warning triangle, and a stop sign's
    // octagon for an error, so no two share a shape.
    ["noticeInfo", [tint(CIRCLE), CIRCLE, "M12 11v5.5", bold("M12 7.6h.01")]],
    ["noticeSuccess", [tint(CIRCLE), CIRCLE, "m8.5 12.5 2.6 2.6 5.4-5.6"]],
    ["noticeWarning", [tint(TRIANGLE), TRIANGLE, "M12 9.5V14", bold("M12 17.2h.01")]],
    ["noticeError", [tint(OCTAGON), OCTAGON, "M12 7.5V13", bold("M12 16.5h.01")]],
    // The row selection column's menu (beside Find & Select): rows as lines,
    // each with its checkbox. Select all rows checks every box; Select
    // visible rows checks the rows a filter leaves, the hidden one between
    // them dotted; Clear selection empties them, with Delete's cross.
    [
      "selectAllRows",
      [
        tint(`${frame(3, 3.5, 5, 5)}${frame(3, 9.5, 5, 5)}${frame(3, 15.5, 5, 5)}`),
        `${frame(3, 3.5, 5, 5)}${frame(3, 9.5, 5, 5)}${frame(3, 15.5, 5, 5)}`,
        "m4.5 6 1 1 1.5-1.5m-2.5 6.5 1 1 1.5-1.5m-2.5 6.5 1 1 1.5-1.5",
        "M11 6h10M11 12h10M11 18h10",
      ],
    ],
    [
      "selectVisibleRows",
      [
        tint(`${frame(3, 3.5, 5, 5)}${frame(3, 15.5, 5, 5)}`),
        `${frame(3, 3.5, 5, 5)}${frame(3, 15.5, 5, 5)}`,
        "m4.5 6 1 1 1.5-1.5m-2.5 12.5 1 1 1.5-1.5",
        "M11 6h10M11 18h10",
        guide("M3 12h18"),
      ],
    ],
    [
      "clearRowSelection",
      [
        `${frame(3, 3.5, 5, 5)}${frame(3, 9.5, 5, 5)}${frame(3, 15.5, 5, 5)}`,
        "M11 6h3.5M11 12h3.5M11 18h3.5",
        "m16.5 9.5 5 5m0-5-5 5",
      ],
    ],
    // Insert › Pictures: a landscape in its frame, the hills tinted under the sun.
    [
      "picture",
      [
        tint("M3.5 16 8.5 11l4.5 4.5 2.5-2.5 4.5 4.5V19h-16.5Z"),
        frame(3, 5, 18, 14),
        "m3.5 16 5-5 4.5 4.5 2.5-2.5 4.5 4.5",
        bold("M16.5 9h.01"),
      ],
    ],
  ],
  // Cells and panes, continued (the rows and columns row is full). This is
  // the sheet's last row: later glyphs take free cells in their family's row.
  [
    // AutoFit: the edges close in on the text they fit.
    ["autoFitRowHeight", ["M4 5.5h16M4 18.5h16", "M8.5 16 12 8l3.5 8M9.6 13.5h4.8"]],
    ["autoFitColumnWidth", ["M6 4v16M18 4v16", "M8.5 16 12 8l3.5 8M9.6 13.5h4.8"]],
    // Freeze Panes' options: Freeze's sheet with only the top row or the
    // first column frozen, and Unfreeze with its edges back to plain lines.
    ["freezeTopRow", [guide("M3 3h18v18H3Z"), tint("M3 3h18v5.5H3Z"), bold("M3 8.5h18")]],
    ["freezeFirstColumn", [guide("M3 3h18v18H3Z"), tint("M3 3h5.5v18H3Z"), bold("M8.5 3v18")]],
    ["unfreezePanes", [guide("M3 3h18v18H3Z"), "M3 8.5h18M8.5 8.5V21"]],
    // Clear Contents: an eraser over the text it removes, dotted; Clear All
    // is the eraser alone.
    [
      "clearContents",
      [
        guide("M3 5h12M3 9h12M3 13h5"),
        tint("M14 21l-3.5-3.5 1.75-1.75 3.5 3.5Z"),
        "M14 21l-3.5-3.5 7-7 3.5 3.5Z",
        "m12.25 15.75 3.5 3.5",
      ],
    ],
    // Fill Down and Fill Right: the first cell, tinted, copied along its
    // column or row, as Auto Fill Options draws the source cell.
    [
      "fillDown",
      [
        tint("M4 3.5h8V9H4Z"),
        "M4 3.5h8V20H4ZM4 9h8M4 14.5h8",
        "M17.5 4.5V19m-2.5-2.5 2.5 2.5 2.5-2.5",
      ],
    ],
    [
      "fillRight",
      [
        tint("M3.5 4H9v8H3.5Z"),
        "M3.5 4H20v8H3.5ZM9 4v8M14.5 4v8",
        "M4.5 17.5H19m-2.5-2.5 2.5 2.5-2.5 2.5",
      ],
    ],
    // Move "Field": the field's chip, as Remove draws it, with an arrow up and down.
    [
      "pivotMoveField",
      [
        tint(frame(3, 9, 11, 6)),
        frame(3, 9, 11, 6),
        "M6 12h5",
        "M18.5 4.5v15m-2.5-12.5 2.5-2.5 2.5 2.5m-5 10 2.5 2.5 2.5-2.5",
      ],
    ],
    // PivotTable Analyze › Select: the pivot with the part each option selects tinted.
    ["selectPivotLabelsValues", [tint("M4 9h16v11H4Z"), PIVOT_GRID]],
    ["selectPivotValues", [tint("M9 9h11v11H9Z"), PIVOT_GRID]],
    ["selectPivotLabels", [tint("M9 4h11v5H9ZM4 9h5v11H4Z"), PIVOT_GRID]],
    ["selectPivotEntire", [tint("M4 4h16v16H4Z"), PIVOT_GRID]],
    // Sheet Right-to-Left: Freeze's dotted sheet with column A, tinted, at
    // the right edge, and the columns running on to the left.
    [
      "sheetRightToLeft",
      [
        guide("M3 3h18v18H3Z"),
        tint("M15.5 3H21v18h-5.5Z"),
        "M15.5 3v18",
        "M12.5 12h-7m2.5-2.5L5.5 12 8 14.5",
      ],
    ],
    // View › Split: the window divided by its two split bars, tinted bands
    // across the frame, where Freeze Panes draws heavy lines.
    [
      "split",
      [
        frame(3, 3, 18, 18),
        tint("M3 10.5h18v3H3ZM10.5 3h3v18h-3Z"),
        "M3 10.5h7.5m3 0H21M3 13.5h7.5m3 0H21M10.5 3v7.5m0 3V21M13.5 3v7.5m0 3V21",
      ],
    ],
    // The formula bar's Enter, a check drawn as large as Close, its Cancel.
    ["enterFormula", ["m4.5 12.5 5 5L19.5 7"]],
  ],
];
