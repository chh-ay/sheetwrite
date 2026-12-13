/**
 * Mantissas of a rounded tick step: each step is one of these times a power
 * of ten. Excel 16.0.20625's automatic major unit is 1, 2 or 5 times a power
 * of ten; it skips 2.5 even where 2.5 would fit.
 */
const STEP_MANTISSAS = [1, 2, 5, 10] as const;

/**
 * When all values are on one side of zero and the smallest magnitude is more
 * than this share of the largest, the axis starts near the data, not at zero.
 * Excel uses the same 5/6 rule, so small changes to large values stay visible.
 */
const ZERO_BASELINE_SHARE = 5 / 6;
/** The share of the data's span Excel 16.0.20625 leaves past an automatic axis end. */
const AUTOMATIC_HEADROOM_SHARE = 0.05;

/** A value axis: the domain ends are tick values, and `ticks` runs from `min` to `max`. */
export interface TickScale {
  min: number;
  max: number;
  step: number;
  ticks: number[];
}

/** `toFixed` accepts at most this many digits. */
const MAX_FRACTION_DIGITS = 100;

/**
 * Division drift in tick units, such as 0.7 / 0.1 = 6.999999999999999. It is
 * relative to the step, so it holds for steps of any size.
 */
const TICK_INDEX_TOLERANCE = 1e-9;

/**
 * The smallest rounded step (1, 2 or 5 × 10^n) that covers `span` in at
 * most `max_ticks` steps, and the decimal places that show its multiples exactly.
 */
function rounded_step(span: number, max_ticks: number): { step: number; decimals: number } {
  const raw_step = span / Math.max(1, max_ticks);
  let exponent = Math.floor(Math.log10(raw_step));
  // The last mantissa, 10, always covers the raw step, so the fallback never applies.
  let mantissa: number =
    STEP_MANTISSAS.find((candidate) => candidate * 10 ** exponent >= raw_step) ?? 10;
  if (mantissa === 10) {
    mantissa = 1;
    exponent += 1;
  }

  const decimals = Math.max(0, -exponent);
  return { step: mantissa * 10 ** exponent, decimals: Math.min(decimals, MAX_FRACTION_DIGITS) };
}

/**
 * Rounded ticks that cover `[dataMin, dataMax]`. With `includeZero`, the axis
 * includes zero unless the data is far from it, so bars and areas have a baseline.
 * Without `headroom`, the axis ends at the first tick past the data, as
 * Excel's radar axis does.
 */
export function tickScale(
  dataMin: number,
  dataMax: number,
  maxTicks: number,
  includeZero: boolean,
  headroom = true,
): TickScale {
  let low = dataMin;
  let high = dataMax;

  if (!Number.isFinite(low) || !Number.isFinite(high)) {
    low = 0;
    high = 1;
  }

  if (includeZero) {
    if (low > 0 && low <= high * ZERO_BASELINE_SHARE) low = 0;
    if (high < 0 && high >= low * ZERO_BASELINE_SHARE) high = 0;
  }

  // A flat series still needs a span to place its ticks around the value.
  if (low === high) {
    const pad = low === 0 ? 1 : Math.abs(low) / 2;
    if (low >= 0 && includeZero) {
      low = 0;
      high = high === 0 ? 1 : high + pad;
    } else {
      low -= pad;
      high += pad;
    }
  }

  // Excel leaves 5% of the data's span past each end that is not zero before it
  // rounds out to the major unit, so a maximum of 8 gets an axis to 9.
  const span = high - low;
  if (headroom && high > 0) high += span * AUTOMATIC_HEADROOM_SHARE;
  if (headroom && low < 0) low -= span * AUTOMATIC_HEADROOM_SHARE;

  const { step, decimals } = rounded_step(high - low, maxTicks);
  const first = Math.floor(low / step + TICK_INDEX_TOLERANCE);
  const last = Math.ceil(high / step - TICK_INDEX_TOLERANCE);
  const ticks: number[] = [];

  // Compute each tick from its index and round it, so float drift never shows as 0.30000000000000004.
  // Adding 0 turns -0 into 0, which would otherwise format as "-0".
  for (let index = first; index <= last; index += 1) {
    ticks.push(Number((index * step).toFixed(decimals)) + 0);
  }

  return { min: ticks[0] ?? low, max: ticks[ticks.length - 1] ?? high, step, ticks };
}

/** At most this many ticks: a tiny Major unit over a wide axis falls back to rounded steps. */
const MAX_BOUNDED_TICKS = 1_000;
/** Significant digits that hide float drift in ticks such as 0.1 × 3. */
const TICK_PRECISION = 12;

/**
 * `scale` with Format Axis's Bounds and Major unit: `min` and `max` replace
 * its ends and `majorUnit` its step, and ticks run from the minimum by the
 * step, as in Excel. Bounds that do not leave a span keep `scale`.
 */
export function boundedTickScale(
  scale: TickScale,
  bounds: { readonly min?: number; readonly max?: number; readonly majorUnit?: number },
  maxTicks: number,
): TickScale {
  if (bounds.min === undefined && bounds.max === undefined && bounds.majorUnit === undefined) {
    return scale;
  }
  const min = bounds.min ?? scale.min;
  const max = bounds.max ?? scale.max;
  if (!(min < max)) return scale;
  const fixed_ends = bounds.min !== undefined || bounds.max !== undefined;
  let step = bounds.majorUnit ?? (fixed_ends ? rounded_step(max - min, maxTicks).step : scale.step);
  if ((max - min) / step > MAX_BOUNDED_TICKS) step = rounded_step(max - min, maxTicks).step;

  const ticks: number[] = [];
  for (let index = 0; ; index += 1) {
    const tick = Number((min + index * step).toPrecision(TICK_PRECISION)) + 0;
    if (tick > max + step * TICK_INDEX_TOLERANCE) break;
    ticks.push(tick);
  }
  return { min, max, step, ticks };
}
