/** The canvas's sheets that play with a pattern: Life, Shops, Words. */
import {
  addPicture,
  cellName,
  COLOR_COUNT,
  COLOR_PARTS,
  colorScale,
  fixedName,
  type NumberControl,
  type NumberPiece,
  type PieceCell,
  type Point,
  type TextControl,
  type TextPiece,
} from "./canvas-piece.js";
import { columnLetters } from "./page-sheet.js";

/* ── Life ─────────────────────────────────────────────────────────── */
const LIFE_COLORS = colorScale([
  [0, 7, 20, 15],
  [12, 8, 38, 28],
  [45, 14, 92, 64],
  [80, 40, 176, 122],
  [99, 90, 232, 170],
  [100, 236, 255, 245],
]);
const ALIVE = 100;
const GLIDER_GUN = [
  "........................O...........",
  "......................O.O...........",
  "............OO......OO............OO",
  "...........O...O....OO............OO",
  "OO........O.....O...OO..............",
  "OO........O...O.OO....O.O...........",
  "..........O.....O.......O...........",
  "...........O...O....................",
  "............OO......................",
] as const;
const GUN_WIDTH = GLIDER_GUN[0].length;
const ACORN = [".O.....", "...O...", "OO..OOO"] as const;
/** A narrower picture has no room for the second gun. */
const TWO_GUNS_COLUMNS = 90;
/** The cells that a press brings to life, and those of a drag. */
const PRESS_MARK: readonly (readonly [down: number, right: number])[] = [
  [0, 0],
  [0, 1],
  [1, 0],
  [-1, 0],
  [0, -1],
];
const DRAG_MARK = PRESS_MARK.slice(0, 3);

/** The first generation: two guns that shoot at each other, and an acorn. */
function first_generation(cols: number, rows: number): Float32Array {
  const cells = new Float32Array(cols * rows);
  const draw = (
    pattern: readonly string[],
    top: number,
    left: number,
    is_flipped = false,
  ): void => {
    pattern.forEach((line, down) => {
      for (let right = 0; right < line.length; right++) {
        const row = top + down;
        const col = left + (is_flipped ? line.length - 1 - right : right);
        if (line[right] !== "O" || row >= rows || col < 0 || col >= cols) continue;
        cells[row * cols + col] = ALIVE;
      }
    });
  };
  draw(GLIDER_GUN, Math.round(rows * 0.08), Math.round(cols * 0.05));
  if (cols > TWO_GUNS_COLUMNS) {
    draw(GLIDER_GUN, Math.round(rows * 0.16), cols - GUN_WIDTH - Math.round(cols * 0.06), true);
  }
  draw(ACORN, Math.round(rows * 0.7), Math.round(cols * 0.5));
  return cells;
}

export function life(): NumberPiece {
  const control: NumberControl = {
    label: "Steps in a second",
    min: 0,
    max: 20,
    step: 1,
    value: 10,
  };
  let first = 0;
  let size = { cols: 0, rows: 0 };
  let before: Float32Array = new Float32Array(0);
  let last_step = 0;
  const bring_to_life = (at: Point, mark: typeof PRESS_MARK): PieceCell[] => {
    const cells: PieceCell[] = [];
    for (const [down, right] of mark) {
      const row = at.row + down;
      const col = at.col + right;
      if (row < 0 || col < 0 || row >= size.rows || col >= size.cols) continue;
      cells.push([first + row, col, ALIVE]);
    }
    return cells;
  };
  return {
    kind: "number",
    name: "Life",
    control,
    cursor: "crosshair",
    about: () =>
      "Conway’s Game of Life: cells live and die by how many neighbours they have. Two guns shoot gliders at each other.",
    focus: () => ({ x: 0.14, y: 0.16 }),
    build(cols, rows) {
      first = rows + 2;
      size = { cols, rows };
      before = first_generation(cols, rows);
      // The generation before stands below the picture as numbers; the picture is the next one.
      const cells: PieceCell[] = [];
      before.forEach((value, index) =>
        cells.push([first + Math.floor(index / cols), index % cols, value]),
      );
      addPicture(cells, cols, rows, (row, col) => {
        const own = cellName(first + row, col);
        const from = cellName(first + Math.max(0, row - 1), Math.max(0, col - 1));
        const to = cellName(first + Math.min(rows - 1, row + 1), Math.min(cols - 1, col + 1));
        return `=LET(n,COUNTIF(${from}:${to},100),IF(OR(n=3,AND(n=4,${own}=100)),100,INT(${own}*0.86)))`;
      });
      return cells;
    },
    colors: () => LIFE_COLORS,
    set: () => [],
    press: (at) => bring_to_life(at, PRESS_MARK),
    drag: (at) => ({ cells: bring_to_life(at, DRAG_MARK) }),
    tick(seconds, values) {
      const cells: PieceCell[] = [];
      if (control.value === 0 || seconds - last_step < 1 / control.value) return { cells };
      last_step = seconds;
      for (let index = 0; index < values.length; index++) {
        const value = values[index] ?? 0;
        if (value === before[index]) continue;
        before[index] = value;
        cells.push([first + Math.floor(index / size.cols), index % size.cols, value]);
      }
      return { cells };
    },
    wrote(row, col, content) {
      if (row >= first) before[(row - first) * size.cols + col] = Number(content);
    },
  };
}

/* ── Shops ────────────────────────────────────────────────────────── */
type Rgb = readonly [red: number, green: number, blue: number];
/** Each shop's color near it and far from it, and where it stands as parts of the picture. */
const SHOPS: readonly { near: Rgb; far: Rgb; x: number; y: number }[] = [
  { near: [232, 72, 48], far: [252, 176, 150], x: 0.18, y: 0.3 },
  { near: [20, 110, 180], far: [150, 206, 238], x: 0.46, y: 0.68 },
  { near: [246, 176, 36], far: [253, 230, 160], x: 0.74, y: 0.26 },
  { near: [12, 128, 92], far: [150, 218, 188], x: 0.86, y: 0.74 },
  { near: [122, 72, 176], far: [206, 182, 234], x: 0.42, y: 0.18 },
  { near: [224, 82, 140], far: [250, 190, 212], x: 0.16, y: 0.82 },
  { near: [62, 72, 88], far: [176, 186, 200], x: 0.62, y: 0.48 },
];
/** How many values, and so colors, each shop's area has. */
const AREA_COLORS = 14;
/** The values of the ring around a shop, and of the shop itself. */
const RING_VALUE = 98;
const RING_COLOR: Rgb = [255, 255, 255];
const SHOP_COLOR: Rgb = [20, 22, 20];

function shop_colors(): Float32Array {
  const colors = new Float32Array(COLOR_COUNT * COLOR_PARTS);
  SHOPS.forEach(({ near, far }, shop) => {
    for (let step = 0; step < AREA_COLORS; step++) {
      const part = step / (AREA_COLORS - 1);
      for (const channel of [0, 1, 2] as const) {
        colors[(shop * AREA_COLORS + step) * COLOR_PARTS + channel] =
          near[channel] + (far[channel] - near[channel]) * part;
      }
    }
  });
  for (let value = RING_VALUE; value < COLOR_COUNT; value++) {
    colors.set(value === RING_VALUE ? RING_COLOR : SHOP_COLOR, value * COLOR_PARTS);
  }
  return colors;
}

function build_shops(
  cols: number,
  rows: number,
  open_count: number,
  places: readonly Point[],
): PieceCell[] {
  const base = rows + 2;
  const time = fixedName(base);
  const open_cell = fixedName(base + 5);
  const cells: PieceCell[] = [
    [base, 0, 0],
    [base + 5, 0, open_count],
  ];
  places.forEach((place, index) => {
    const x = cellName(base + 1, index);
    const y = cellName(base + 2, index);
    cells.push(
      [base + 1, index, Math.round(place.col)],
      [base + 2, index, Math.round(place.row)],
      // Each shop sways a little; one that is closed stands far away.
      [
        base + 3,
        index,
        `=IF(COLUMN()>${open_cell},9999,ROUND(${x}+${(cols / 60).toFixed(1)}*SIN(${time}*0.7+COLUMN()*2),0))`,
      ],
      [base + 4, index, `=ROUND(${y}+${(rows / 40).toFixed(1)}*COS(${time}*0.6+COLUMN()*3),0)`],
    );
    // How far each column and each row is from this shop, squared; the last digit (of 8) says which shop it is.
    const across = `=(COLUMN()-${fixedName(base + 3, index)})^2*8+${index}`;
    const down = `=(ROW()-${fixedName(base + 4, index)})^2*8`;
    for (let col = 0; col < cols; col++) cells.push([base + 7 + index, col, across]);
    for (let row = 0; row < rows; row++) cells.push([row, cols + index, down]);
  });
  const ring = Math.max(2.5, cols / 45).toFixed(1);
  addPicture(cells, cols, rows, (row, col) => {
    const ways = places
      .map(
        (_, index) =>
          `${columnLetters(col)}$${base + 8 + index}+$${columnLetters(cols + index)}${row + 1}`,
      )
      .join(",");
    return `=LET(v,MIN(${ways}),m,INT(v/8),IF(m<4,100,IF(m<10,${RING_VALUE},MOD(v,8)*${AREA_COLORS}+MIN(${AREA_COLORS - 1},INT(SQRT(m)/${ring})*1.4))))`;
  });
  return cells;
}

export function shops(): NumberPiece {
  const colors = shop_colors();
  const control: NumberControl = {
    label: "Shops",
    min: 2,
    max: SHOPS.length,
    step: 1,
    value: SHOPS.length,
  };
  let base = 0;
  let places: Point[] = [];
  let held = 0;
  return {
    kind: "number",
    name: "Shops",
    control,
    cursor: "move",
    about: () =>
      "A map in coloured areas. Each point has the colour of the shop that is nearest to it.",
    focus: () => ({ x: 0.55, y: 0.45 }),
    build(cols, rows) {
      base = rows + 2;
      places = SHOPS.map(({ x, y }) => ({ col: x * cols, row: y * rows }));
      return build_shops(cols, rows, control.value, places);
    },
    colors: () => colors,
    set: (open_count) => [[base + 5, 0, open_count]],
    press({ col, row }) {
      const away = places
        .slice(0, control.value)
        .map((place) => (place.col - col) ** 2 + (place.row - row) ** 2);
      held = away.indexOf(Math.min(...away));
      return [];
    },
    drag({ col, row }) {
      places[held] = { col, row };
      return {
        cells: [
          [base + 1, held, col],
          [base + 2, held, row],
        ],
      };
    },
    tick: (seconds) => ({ cells: [[base, 0, seconds]] }),
  };
}

/* ── Words ────────────────────────────────────────────────────────── */
const WORD_COLORS = colorScale([
  [0, 150, 14, 36],
  [16, 206, 30, 48],
  [24, 226, 48, 52],
  [25, 255, 150, 104],
  [60, 255, 210, 120],
  [100, 255, 250, 232],
]);
const LONGEST_TEXT = 24;
const FIRST_CODE = 32;
const LAST_CODE = 126;
const RGBA_PARTS = 4;
const MIDDLE_GRAY = 128;

/** Each letter of the page's headline font as columns of 0 and 1, as high as the picture. */
function letter_table(cols: number, rows: number): string[][] {
  const high = Math.min(rows * 0.62, cols * 0.42);
  const canvas = document.createElement("canvas");
  canvas.width = Math.ceil(high * 2);
  canvas.height = rows;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  if (context === null) throw new Error("This browser has no canvas");
  context.font = `800 ${high}px "Archivo Expanded", "Arial Black", sans-serif`;
  context.textBaseline = "alphabetic";
  const table: string[][] = [];
  for (let code = FIRST_CODE; code <= LAST_CODE; code++) {
    const letter = String.fromCharCode(code);
    const measured = Math.max(3, Math.round(context.measureText(letter).width));
    const width = Math.min(cols, canvas.width, measured);
    context.fillStyle = "#fff";
    context.fillRect(0, 0, canvas.width, rows);
    context.fillStyle = "#000";
    context.fillText(letter, 0, rows * 0.5 + high * 0.35);
    const { data: rgba } = context.getImageData(0, 0, width, rows);
    const strips: string[] = [];
    for (let x = 0; x < width; x++) {
      let strip = "";
      for (let y = 0; y < rows; y++) {
        strip += (rgba[(y * width + x) * RGBA_PARTS] ?? 0) < MIDDLE_GRAY ? "1" : "0";
      }
      strips.push(strip);
    }
    table.push(strips);
  }
  return table;
}

/** The rows below the picture: the text, its letters, the picture's columns, and the font. */
function word_rows(rows: number) {
  const base = rows + 2;
  return {
    text: base,
    time: base + 1,
    slide: base + 2,
    code: base + 4,
    width: base + 5,
    start: base + 6,
    place: base + 8,
    letter: base + 9,
    strip: base + 10,
    table: base + 12,
  };
}

/** An empty field still has one letter, a space. */
const text_content = (text: string): string => `'${text || " "}`;

function build_words(cols: number, rows: number, text: string): PieceCell[] {
  const at = word_rows(rows);
  const [text_cell, time] = [fixedName(at.text), fixedName(at.time)];
  const cells: PieceCell[] = [
    [at.text, 0, text_content(text)],
    [at.time, 0, 0],
    [at.slide, 0, 0],
  ];
  const table = letter_table(cols, rows);
  table.forEach((strips, index) => {
    strips.forEach((strip, col) => cells.push([at.table + index, col, `'${strip}`]));
    cells.push([at.table + index, cols, strips.length]);
  });
  const last_row = at.table + table.length - 1;
  const widths = `${fixedName(at.table, cols)}:${fixedName(last_row, cols)}`;
  for (let col = 0; col < LONGEST_TEXT; col++) {
    const code = cellName(at.code, col);
    cells.push(
      [
        at.code,
        col,
        `=IF(COLUMN()>LEN(${text_cell}),0,MIN(${LAST_CODE},MAX(${FIRST_CODE},CODE(MID(${text_cell},COLUMN(),1)))))`,
      ],
      [at.width, col, `=IF(${code}=0,0,INDEX(${widths},${code}-${FIRST_CODE - 1}))`],
      [
        at.start,
        col,
        col === 0 ? 0 : `=${cellName(at.start, col - 1)}+${cellName(at.width, col - 1)}`,
      ],
    );
  }
  const across = (row: number): string => `${fixedName(row)}:${fixedName(row, LONGEST_TEXT - 1)}`;
  const whole_width = `SUM(${across(at.width)})`;
  const strips = `${fixedName(at.table)}:${fixedName(last_row, cols - 1)}`;
  const gap = Math.round(cols * 0.18);
  const way = `INT(${time}*${(cols / 13).toFixed(1)})+${fixedName(at.slide)}`;
  for (let col = 0; col < cols; col++) {
    const place = cellName(at.place, col);
    const letter = cellName(at.letter, col);
    cells.push(
      [at.place, col, `=MOD(COLUMN()-1+${way},${whole_width}+${gap})`],
      [at.letter, col, `=IF(${place}>=${whole_width},0,MATCH(${place},${across(at.start)},1))`],
      [
        at.strip,
        col,
        `=IF(${letter}=0,"",INDEX(${strips},INDEX(${across(at.code)},${letter})-${FIRST_CODE - 1},${place}-INDEX(${across(at.start)},${letter})+1))`,
      ],
    );
  }
  addPicture(
    cells,
    cols,
    rows,
    (_, col) =>
      `=IF(MID(${columnLetters(col)}$${at.strip + 1},ROW(),1)="1",64+34*SIN(COLUMN()/16+ROW()/11-${time}*1.7),12+9*SIN(COLUMN()/23-ROW()/9+${time}))`,
  );
  return cells;
}

export function words(): TextPiece {
  const control: TextControl = {
    label: "Your words",
    longest: LONGEST_TEXT,
    value: "Type your own words",
  };
  let at = word_rows(0);
  let slide = 0;
  return {
    kind: "text",
    name: "Words",
    control,
    cursor: "ew-resize",
    about: () => `The words “${control.value}” pass by in large letters.`,
    focus: () => ({ x: 0.3, y: 0.5 }),
    build(cols, rows) {
      at = word_rows(rows);
      return build_words(cols, rows, control.value);
    },
    colors: () => WORD_COLORS,
    set: (text) => [[at.text, 0, text_content(text)]],
    drag({ step }) {
      slide -= step;
      return { cells: [[at.slide, 0, slide]] };
    },
    tick: (seconds) => ({ cells: [[at.time, 0, seconds]] }),
  };
}
