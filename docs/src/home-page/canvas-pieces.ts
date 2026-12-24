import { life, shops, words } from "./canvas-patterns.js";
/** The canvas's sheets in the order of its tabs, and those that show a scene: Evening, Planet, Rain. */
import {
  addPicture,
  cellName,
  colorScale,
  fixedName,
  type NumberControl,
  type NumberPiece,
  type Piece,
  type PieceCell,
  STAR,
} from "./canvas-piece.js";
import { clamp, columnLetters } from "./page-sheet.js";

/* ── Evening ──────────────────────────────────────────────────────── */
const DUSK = colorScale([
  [0, 6, 9, 28],
  [14, 19, 21, 62],
  [28, 52, 33, 99],
  [42, 112, 45, 112],
  [55, 186, 63, 94],
  [68, 233, 104, 66],
  [80, 250, 160, 72],
  [91, 255, 214, 134],
  [100, 255, 250, 228],
]);
const NOON = colorScale([
  [0, 8, 30, 48],
  [20, 21, 68, 92],
  [40, 40, 118, 154],
  [58, 88, 168, 201],
  [74, 146, 205, 226],
  [88, 212, 237, 243],
  [100, 255, 255, 250],
]);
const MOON = { x: 0.24, y: 0.2 } as const;
const LOW_SUN = { x: 0.72, y: 0.42 } as const;
const NIGHT_HOUR = 20.6;
const SUNSET_HOUR = 16.5;
const DAY_HOUR = 10;
const DARK_THEME_HOUR = 21.2;
const LIGHT_THEME_HOUR = 18.6;
/** The sun rises at 6 and sets 14 hours later. */
const SUNRISE_HOUR = 6;
const SUN_HOURS = 14;
/** Where the sun rises, and how far it goes, as parts of the picture's width. */
const SUN_START = 0.14;
const SUN_WAY = 0.72;
/** The columns that the sizes of the sun, the moon and the hills are drawn for. */
const EVENING_COLUMNS = 174;

/** The rows below the picture that hold what its formulas share. */
function evening_rows(rows: number) {
  const base = rows + 2;
  return {
    hour: base,
    x: base + 1,
    y: base + 2,
    day: base + 3,
    night: base + 4,
    wave: base + 5,
    far: base + 7,
    middle: base + 8,
    near: base + 9,
  };
}

/** The sun's place, the light, and the outlines of three rows of hills. */
function evening_shared(cols: number, rows: number, horizon: number, hour: number): PieceCell[] {
  const at = evening_rows(rows);
  const hour_cell = fixedName(at.hour);
  const sun_angle = `PI()*(${hour_cell}-${SUNRISE_HOUR})/${SUN_HOURS}`;
  const cells: PieceCell[] = [
    [at.hour, 0, hour],
    [at.wave, 0, 0],
    [
      at.x,
      0,
      `=${(cols * SUN_START).toFixed(1)}+${(cols * SUN_WAY).toFixed(1)}*(${hour_cell}-${SUNRISE_HOUR})/${SUN_HOURS}`,
    ],
    [at.y, 0, `=${horizon + 1}-${(horizon * 0.8).toFixed(1)}*SIN(${sun_angle})`],
    [at.day, 0, `=MAX(0,SIN(${sun_angle}))`],
    [at.night, 0, `=MAX(0,MIN(1,ABS(${hour_cell}-13)/2-3.4))`],
  ];
  const x = `(COLUMN()/${((10 * cols) / EVENING_COLUMNS).toFixed(2)})`;
  const high = (part: number): string => (rows * part).toFixed(1);
  const far = `=${horizon}-${high(0.15)}-${high(0.055)}*SIN(${x}*0.9+1)-${high(0.03)}*SIN(${x}*2.3)-1.2*SIN(${x}*6.1)`;
  const middle = `=${horizon}-${high(0.075)}-${high(0.05)}*SIN(${x}*0.7+4)-${high(0.022)}*SIN(${x}*1.9+2)-0.9*SIN(${x}*7.3)`;
  const near = `=${horizon}-${high(0.012)}-${high(0.05)}*SIN(${x}*0.45+5.2)-0.8*SIN(${x}*4.7)`;
  for (let col = 0; col < cols; col++) {
    cells.push([at.far, col, far], [at.middle, col, middle], [at.near, col, near]);
  }
  return cells;
}

/** The glow around the sun, and the whole sky with the sun, the moon and the stars. */
function evening_sky(cols: number, rows: number, horizon: number): { glow: string; sky: string } {
  const at = evening_rows(rows);
  const [day, night] = [fixedName(at.day), fixedName(at.night)];
  const size = cols / EVENING_COLUMNS;
  const away = `SQRT((COLUMN()-${fixedName(at.x)})^2+(ROW()-${fixedName(at.y)})^2)`;
  const glow = `EXP(-${away}/${(17 * size + 5).toFixed(0)})`;
  // A crescent: inside one circle and outside another.
  const radius = 6 * size + 1.5;
  const from_moon = (right: number, up: number): string => {
    const col = Math.round(cols * MOON.x) + right * radius;
    const row = Math.round(rows * MOON.y) - up * radius;
    return `((COLUMN()-${col.toFixed(1)})^2+(ROW()-${row.toFixed(1)})^2)`;
  };
  const moon_away = from_moon(0, 0);
  const moon = `AND(${night}>0.5,${moon_away}<${(radius ** 2).toFixed(1)},${from_moon(0.5, 0.3)}>${((radius * 0.86) ** 2).toFixed(1)})`;
  const star = `AND(${night}>0.5,${moon_away}>${(radius ** 2 * 1.3).toFixed(1)},${STAR})`;
  const sky =
    `IF(${away}<${(4.6 * size + 1).toFixed(1)},100-60*${night},IF(${moon},97,IF(${star},93,` +
    `(1-${night}*0.8)*(16+38*${day}^0.7+ROW()*${(27 / horizon).toFixed(3)}+62*${glow})+20*${night}*EXP(-SQRT(${moon_away})/${(14 * size + 3).toFixed(0)}))))`;
  return { glow, sky };
}

function build_evening(cols: number, rows: number, hour: number): PieceCell[] {
  const horizon = Math.round(rows * 0.63);
  const at = evening_rows(rows);
  const [day, night, wave] = [fixedName(at.day), fixedName(at.night), fixedName(at.wave)];
  const { glow, sky } = evening_sky(cols, rows, horizon);
  const ripple = (5 * (cols / EVENING_COLUMNS) + 1).toFixed(1);
  const cells = evening_shared(cols, rows, horizon, hour);
  addPicture(cells, cols, rows, (row, col) => {
    const column = columnLetters(col);
    if (row < horizon) {
      return (
        `=IF(ROW()>${column}$${at.near + 1},4+7*${day},IF(ROW()>${column}$${at.middle + 1},9+17*${day}+9*${glow},` +
        `IF(ROW()>${column}$${at.far + 1},17+25*${day}-5*${night}+22*${glow},${sky})))`
      );
    }
    const mirrored = Math.max(1, Math.round(horizon - (row - horizon) * 1.55));
    return `=${column}${mirrored}*(0.74+0.24*SIN(ROW()*2.1+COLUMN()/${ripple}+${wave})*SIN(ROW()*0.7-${wave}*0.6+COLUMN()/17))`;
  });
  return cells;
}

function evening(): NumberPiece {
  const mixed = new Float32Array(DUSK.length);
  let at = evening_rows(0);
  let width = 1;
  let is_chosen = false;
  const hour_of_theme = (): number =>
    document.documentElement.dataset.theme === "dark" ? DARK_THEME_HOUR : LIGHT_THEME_HOUR;
  const control: NumberControl = {
    label: "Hour",
    min: 5,
    max: 22,
    step: 0.1,
    value: hour_of_theme(),
  };
  return {
    kind: "number",
    name: "Evening",
    control,
    cursor: "ew-resize",
    about() {
      if (control.value > NIGHT_HOUR) {
        return "A lake between mountains at night, with stars and a crescent moon.";
      }
      if (control.value > SUNSET_HOUR) {
        return "A lake between mountains at sunset. The sun stands low on the right, and the water mirrors it.";
      }
      return control.value > DAY_HOUR
        ? "A lake between mountains by day, under a high sun."
        : "A lake between mountains in the morning. The sun stands low on the left.";
    },
    focus: () => (control.value > NIGHT_HOUR ? MOON : LOW_SUN),
    themeValue: () => (is_chosen ? null : hour_of_theme()),
    build(cols, rows) {
      width = cols;
      at = evening_rows(rows);
      return build_evening(cols, rows, control.value);
    },
    colors(value_at) {
      const light = clamp((Number(value_at(at.day, 0)) - 0.45) * 2.2, 0, 1);
      for (let index = 0; index < mixed.length; index++) {
        const dusk = DUSK[index] ?? 0;
        mixed[index] = dusk + ((NOON[index] ?? 0) - dusk) * light;
      }
      return mixed;
    },
    set(hour, is_by_reader) {
      is_chosen ||= is_by_reader;
      return [[at.hour, 0, hour]];
    },
    drag: ({ col }) => ({
      control: SUNRISE_HOUR + ((col / width - SUN_START) / SUN_WAY) * SUN_HOURS,
    }),
    tick: (seconds) => ({ cells: [[at.wave, 0, seconds * 3.2]] }),
  };
}

/* ── Planet ───────────────────────────────────────────────────────── */
// Sea, land, and ice with clouds: three scales in one, each from its night side to its day side.
const PLANET_COLORS = colorScale([
  [0, 5, 6, 15],
  [12, 9, 30, 70],
  [40, 74, 168, 222],
  [41, 12, 26, 20],
  [58, 58, 110, 62],
  [77, 226, 206, 142],
  [78, 40, 48, 76],
  [99, 255, 255, 255],
  [100, 255, 255, 255],
]);
const FULL_TURN = 360;
const DEGREES_PER_RADIAN = 57;
const TURN_STEP = 1.6;

function build_planet(cols: number, rows: number, radius: number, degrees: number): PieceCell[] {
  const start = rows + 2;
  const spin = fixedName(start, 1);
  const middle = { col: (cols + 1) / 2, row: (rows + 1) / 2 };
  const divisor = radius.toFixed(1);
  // Below the picture stand, for each point of the ball, its longitude and its light; they never change.
  const longitude_row = rows + 4;
  const light_row = rows * 2 + 5;
  const right = `(COLUMN()-${middle.col})/${divisor}`;
  const down_from = (first: number): string => `(ROW()-${first + middle.row})/${divisor}`;
  const [down, longitude_down, light_down] = [0, longitude_row, light_row].map(down_from);
  const space = `=LET(s,1-(${right})^2-(${down})^2,IF(AND(s<-0.12,${STAR}),99,26*EXP(s*9)))`;
  const longitude = `=ATAN2(SQRT(MAX(0,1-(${right})^2-(${longitude_down})^2)),${right})`;
  const light = `=MAX(0.04,0.62*SQRT(MAX(0,1-(${right})^2-(${light_down})^2))-0.6*${right}-0.5*${light_down})`;
  const cells: PieceCell[] = [
    [start, 0, degrees],
    [start, 1, `=RADIANS(${fixedName(start)})`],
  ];
  addPicture(cells, cols, rows, (row, col) => {
    const x = (col + 1 - middle.col) / radius;
    const y = (row + 1 - middle.row) / radius;
    if (x * x + y * y >= 1) return space;
    cells.push([longitude_row + row, col, longitude], [light_row + row, col, light]);
    const angle = `(${cellName(longitude_row + row, col)}+${spin})`;
    const day = cellName(light_row + row, col);
    const wave = (times: number, shift: number): string =>
      `SIN(${angle}*${times}${shift >= 0 ? "+" : ""}${shift.toFixed(2)})`;
    const cloud =
      Math.abs(y) > 0.9
        ? "TRUE"
        : `${wave(3, y * 12)}+${wave(6, -y * 7)}+0.4*${wave(13, y * 17)}>1.5`;
    const land = `${wave(2, y * 3)}+0.7*${wave(3, 2 - y * 5)}+0.4*${wave(5, y * 9)}+0.25*${wave(11, -y * 13)}>0.45`;
    return `=IF(${cloud},78+21*${day},IF(${land},41+36*${day},3+37*${day}))`;
  });
  return cells;
}

function planet(): NumberPiece {
  let start = 0;
  let radius = 1;
  const control: NumberControl = { label: "Turn", min: 0, max: FULL_TURN, step: 1, value: 40 };
  return {
    kind: "number",
    name: "Planet",
    control,
    cursor: "grab",
    about: () =>
      "A planet with seas, land and clouds, turning in front of the stars. Its light comes from the upper left.",
    focus: () => ({ x: 0.36, y: 0.3 }),
    build(cols, rows) {
      start = rows + 2;
      radius = Math.min(cols, rows) * 0.45;
      return build_planet(cols, rows, radius, control.value);
    },
    colors: () => PLANET_COLORS,
    set: (degrees) => [[start, 0, degrees]],
    drag({ moved, control: from }) {
      const degrees = (from - (moved / radius) * DEGREES_PER_RADIAN) % FULL_TURN;
      return { control: (degrees + FULL_TURN) % FULL_TURN };
    },
    tick: () => ({ control: (control.value + TURN_STEP) % FULL_TURN }),
  };
}

/* ── Rain ─────────────────────────────────────────────────────────── */
const RAIN_COLORS = colorScale([
  [0, 2, 18, 30],
  [30, 5, 48, 66],
  [48, 9, 82, 100],
  [60, 58, 158, 166],
  [78, 178, 230, 220],
  [100, 255, 255, 255],
]);
/** Where the first drops fell, as parts of the picture, and when; the last two have faded. */
const FIRST_DROPS = [
  { x: 0.32, y: 0.42, seconds: -1.5 },
  { x: 0.68, y: 0.58, seconds: -0.8 },
  { x: 0.5, y: 0.2, seconds: -2.4 },
  { x: 0.1, y: 0.9, seconds: -9 },
  { x: 0.1, y: 0.9, seconds: -9 },
] as const;
/** The control counts the drops in this many seconds. */
const RAIN_SECONDS = 10;

function build_rain(cols: number, rows: number): PieceCell[] {
  const base = rows + 2;
  const now = fixedName(base);
  const speed = (cols / 8).toFixed(1);
  const cells: PieceCell[] = [[base, 0, 0]];
  const rings = FIRST_DROPS.map(({ x, y, seconds }, index) => {
    cells.push(
      [base + 1, index, Math.round(x * cols)],
      [base + 2, index, Math.round(y * rows)],
      [base + 3, index, seconds],
    );
    const col = fixedName(base + 1, index);
    const row = fixedName(base + 2, index);
    const born = fixedName(base + 3, index);
    return `IF(${now}-${born}>5,0,LET(t,${now}-${born},r,SQRT((COLUMN()-${col})^2+(ROW()-${row})^2)-t*${speed},IF(ABS(r)>16,0,58*COS(r*0.62)*EXP(-r*r/70-t*0.5))))`;
  });
  const formula = `=48+${rings.join("+")}`;
  addPicture(cells, cols, rows, () => formula);
  return cells;
}

function rain(): NumberPiece {
  const control: NumberControl = {
    label: "Drops in 10 seconds",
    min: 0,
    max: 20,
    step: 1,
    value: 10,
  };
  let base = 0;
  let size = { cols: 0, rows: 0 };
  let next = 0;
  let last_drop = 0;
  let time = 0;
  /** A new drop takes the place of the oldest one. */
  const drop = (col: number, row: number): PieceCell[] => {
    const at = next;
    next = (next + 1) % FIRST_DROPS.length;
    return [
      [base + 1, at, Math.round(col) + 1],
      [base + 2, at, Math.round(row) + 1],
      [base + 3, at, time],
    ];
  };
  return {
    kind: "number",
    name: "Rain",
    control,
    cursor: "crosshair",
    about: () => "Rings spread on dark water where drops fall, and cross each other.",
    focus: () => ({ x: 0.5, y: 0.5 }),
    build(cols, rows) {
      base = rows + 2;
      size = { cols, rows };
      return build_rain(cols, rows);
    },
    colors: () => RAIN_COLORS,
    set: () => [],
    press: ({ col, row }) => drop(col, row),
    drag: ({ col, row, far }) => ({ cells: far ? drop(col, row) : [] }),
    tick(seconds) {
      time = seconds;
      const cells: PieceCell[] = [[base, 0, seconds]];
      if (control.value > 0 && seconds - last_drop > RAIN_SECONDS / control.value) {
        last_drop = seconds;
        cells.push(...drop(Math.random() * size.cols, Math.random() * size.rows));
      }
      return { cells };
    },
  };
}

/** Makes the sheet of each tab, in the order of the tabs. */
export const CANVAS_PIECES: readonly (() => Piece)[] = [evening, planet, rain, life, shops, words];
