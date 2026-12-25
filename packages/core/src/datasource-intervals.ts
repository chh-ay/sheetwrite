/** Half-open row interval shared by coverage, request ownership, and wait samples. */
export interface RowBand {
  start: number;
  end: number;
}

export function rowsIntersect(a: RowBand, b: RowBand): boolean {
  return a.start < b.end && b.start < a.end;
}

/** Whether two ascending column lists share a column. */
export function columnsIntersect(a: readonly number[], b: readonly number[]): boolean {
  let left = 0;
  let right = 0;
  while (left < a.length && right < b.length) {
    const left_column = a[left]!;
    const right_column = b[right]!;
    if (left_column === right_column) return true;
    if (left_column < right_column) left += 1;
    else right += 1;
  }
  return false;
}

/** How many of the ascending `columns` the ascending `wanted` also holds. */
export function sharedColumns(columns: readonly number[], wanted: readonly number[]): number {
  let shared = 0;
  let left = 0;
  let right = 0;
  while (left < columns.length && right < wanted.length) {
    const left_column = columns[left] ?? 0;
    const right_column = wanted[right] ?? 0;
    if (left_column === right_column) {
      shared += 1;
      left += 1;
      right += 1;
    } else if (left_column < right_column) {
      left += 1;
    } else {
      right += 1;
    }
  }
  return shared;
}

/** Whether the ascending `superset` holds every one of the ascending `columns`. */
export function columnsSubset(columns: readonly number[], superset: readonly number[]): boolean {
  let candidate = 0;
  let available = 0;
  while (candidate < columns.length && available < superset.length) {
    if (columns[candidate] === superset[available]) {
      candidate += 1;
      available += 1;
    } else if (columns[candidate]! > superset[available]!) {
      available += 1;
    } else {
      return false;
    }
  }
  return candidate === columns.length;
}

/** Sorted, disjoint half-open intervals. */
export class SparseIntervals {
  private readonly bands: RowBand[] = [];

  copy(): SparseIntervals {
    const copy = new SparseIntervals();
    for (const { start, end } of this.bands) copy.bands.push({ start, end });
    return copy;
  }

  get bandCount(): number {
    return this.bands.length;
  }

  get length(): number {
    let length = 0;
    for (const band of this.bands) length += band.end - band.start;
    return length;
  }

  first(): RowBand | undefined {
    return this.bands[0];
  }

  clear(): void {
    this.bands.length = 0;
  }

  atOrAfter(row: number): RowBand | undefined {
    return band_at_or_after(this.bands, row);
  }

  covers(start: number, end: number): boolean {
    if (start >= end) return true;
    const band = this.atOrAfter(start);
    return band !== undefined && band.start <= start && band.end >= end;
  }

  intersects(start: number, end: number): boolean {
    const band = this.atOrAfter(start);
    return band !== undefined && band.start < end;
  }

  intersections(start: number, end: number): RowBand[] {
    const result: RowBand[] = [];
    let band = this.atOrAfter(start);

    while (band && band.start < end) {
      result.push({ start: Math.max(start, band.start), end: Math.min(end, band.end) });
      band = this.atOrAfter(band.end);
    }

    return result;
  }

  add(start: number, end: number): void {
    if (start >= end) return;

    let index = index_ending_after(this.bands, start - 1);
    let next_start = start;
    let next_end = end;
    const first = index;

    while (
      index < this.bands.length &&
      (this.bands[index]?.start ?? Number.POSITIVE_INFINITY) <= next_end
    ) {
      const band = this.bands[index];
      if (!band) break;
      next_start = Math.min(next_start, band.start);
      next_end = Math.max(next_end, band.end);
      index += 1;
    }

    this.bands.splice(first, index - first, { start: next_start, end: next_end });
  }

  remove(start: number, end: number): void {
    if (start >= end) return;

    const first = index_ending_after(this.bands, start);
    const kept: RowBand[] = [];
    let last = first;
    for (let band = this.bands[last]; band && band.start < end; band = this.bands[++last]) {
      if (band.start < start) kept.push({ start: band.start, end: start });
      if (band.end > end) kept.push({ start: end, end: band.end });
    }
    if (last > first) this.bands.splice(first, last - first, ...kept);
  }

  insert(at: number, count: number): void {
    const bands = this.bands.splice(0);
    for (const { start, end } of bands) {
      if (start >= at) this.bands.push({ start: start + count, end: end + count });
      else if (end <= at) this.bands.push({ start, end });
      else this.bands.push({ start, end: at }, { start: at + count, end: end + count });
    }
  }

  delete(at: number, count: number): void {
    this.remove(at, at + count);
    const bands = this.bands.splice(0);
    for (const { start, end } of bands) {
      const shift = start >= at ? count : 0;
      this.add(start - shift, end - shift);
    }
  }

  move(from: number, count: number, to: number): void {
    const moved = this.intersections(from, from + count);
    this.delete(from, count);
    this.insert(to, count);
    for (const { start, end } of moved) this.add(start - from + to, end - from + to);
  }

  forEachGap(start: number, end: number, visit: (start: number, end: number) => void): void {
    let cursor = start;
    let band = this.atOrAfter(start);

    while (cursor < end) {
      if (!band || band.start >= end) {
        visit(cursor, end);
        return;
      }

      if (band.start > cursor) visit(cursor, Math.min(end, band.start));
      cursor = Math.max(cursor, band.end);
      band = this.atOrAfter(cursor);
    }
  }
}

/** Per-physical-column row coverage; empty column metadata is removed eagerly. */
export class SparseColumnIntervals {
  private readonly columns = new Map<number, SparseIntervals>();

  copy(): SparseColumnIntervals {
    const copy = new SparseColumnIntervals();
    for (const [column, rows] of this.columns) copy.columns.set(column, rows.copy());
    return copy;
  }

  get bandCount(): number {
    let count = 0;
    for (const rows of this.columns.values()) count += rows.bandCount;
    return count;
  }

  get columnCount(): number {
    return this.columns.size;
  }

  clear(): void {
    this.columns.clear();
  }

  rows(column: number): SparseIntervals | undefined {
    return this.columns.get(column);
  }

  add(columns: readonly number[], start: number, end: number): void {
    if (start >= end) return;

    for (const column of columns) {
      let rows = this.columns.get(column);

      if (!rows) {
        rows = new SparseIntervals();
        this.columns.set(column, rows);
      }

      rows.add(start, end);
    }
  }

  remove(columns: readonly number[], start: number, end: number): void {
    for (const column of columns) this.removeColumn(column, start, end);
  }

  /** Drop every row of `[start, end)` that the ascending `spans` pairs miss. */
  retainRuns(column: number, start: number, end: number, spans: Uint32Array): void {
    let cursor = start;
    for (let index = 0; index < spans.length; index += 2) {
      const span_start = spans[index];
      const span_end = spans[index + 1];
      if (span_start === undefined || span_end === undefined) {
        throw new Error("Sheetwrite: loaded row spans are not a pair sequence");
      }
      if (span_end <= cursor) continue;
      if (span_start >= end) break;
      if (span_start > cursor) this.removeColumn(column, cursor, Math.min(span_start, end));
      cursor = Math.min(span_end, end);
      if (cursor >= end) return;
    }
    if (cursor < end) this.removeColumn(column, cursor, end);
  }

  removeColumn(column: number, start: number, end: number): void {
    const rows = this.columns.get(column);
    if (!rows) return;
    rows.remove(start, end);
    if (rows.bandCount === 0) this.columns.delete(column);
  }

  covers(start: number, end: number, columns: readonly number[]): boolean {
    for (const column of columns) {
      if (!this.columns.get(column)?.covers(start, end)) return false;
    }
    return true;
  }

  changeRows(change: (rows: SparseIntervals) => void): void {
    for (const [column, rows] of this.columns) {
      change(rows);
      if (rows.bandCount === 0) this.columns.delete(column);
    }
  }

  /** `null` drops a column. */
  remapColumns(remap: (column: number) => number | null): void {
    const columns = [...this.columns];
    this.columns.clear();
    for (const [column, rows] of columns) {
      const index = remap(column);
      if (index !== null) this.columns.set(index, rows);
    }
  }

  firstRectangle(): { start: number; end: number; columns: number[] } | null {
    const first_column = [...this.columns.keys()].sort((a, b) => a - b)[0];
    if (first_column === undefined) return null;

    const band = this.columns.get(first_column)?.first();
    if (!band) return null;

    const columns: number[] = [];

    for (const [column, rows] of this.columns) {
      if (rows.covers(band.start, band.end)) columns.push(column);
    }

    columns.sort((a, b) => a - b);

    return { start: band.start, end: band.end, columns };
  }
}

interface OwnerBand extends RowBand {
  owner: number;
}

class SparseOwnerIntervals {
  private readonly bands: OwnerBand[] = [];

  get bandCount(): number {
    return this.bands.length;
  }

  atOrAfter(row: number): OwnerBand | undefined {
    return band_at_or_after(this.bands, row);
  }

  intersects(start: number, end: number): boolean {
    const band = this.atOrAfter(start);
    return band !== undefined && band.start < end;
  }

  forEachGap(start: number, end: number, visit: (start: number, end: number) => void): void {
    let cursor = start;
    let band = this.atOrAfter(start);

    while (cursor < end) {
      if (!band || band.start >= end) {
        visit(cursor, end);
        return;
      }

      if (band.start > cursor) visit(cursor, Math.min(end, band.start));
      cursor = Math.max(cursor, band.end);
      band = this.atOrAfter(cursor);
    }
  }

  add(start: number, end: number, owner: number): void {
    if (start >= end) return;
    const index = this.bands.findIndex((band) => band.start >= start);
    const insert_at = index < 0 ? this.bands.length : index;
    const previous = this.bands[insert_at - 1];
    const next = this.bands[insert_at];
    if ((previous && previous.end > start) || (next && next.start < end)) {
      throw new Error("Overlapping datasource request ownership");
    }

    this.bands.splice(insert_at, 0, { start, end, owner });
  }

  /** Takes the rows of `[start, end)` from `owner`, which keeps its other rows. */
  release(owner: number, start: number, end: number): void {
    for (let index = this.bands.length - 1; index >= 0; index -= 1) {
      const band = this.bands[index];
      if (band?.owner !== owner || band.start >= end || band.end <= start) continue;

      const kept: OwnerBand[] = [];
      if (band.start < start) kept.push({ start: band.start, end: start, owner });
      if (band.end > end) kept.push({ start: end, end: band.end, owner });

      this.bands.splice(index, 1, ...kept);
    }
  }

  removeOwner(owner: number): void {
    for (let index = this.bands.length - 1; index >= 0; index -= 1) {
      if (this.bands[index]?.owner === owner) this.bands.splice(index, 1);
    }
  }
}

/** Sparse request ownership indexed only by columns with active work. */
export class SparseColumnOwners {
  private readonly columns = new Map<number, SparseOwnerIntervals>();

  get bandCount(): number {
    let count = 0;
    for (const rows of this.columns.values()) count += rows.bandCount;
    return count;
  }

  get columnCount(): number {
    return this.columns.size;
  }

  clear(): void {
    this.columns.clear();
  }

  rows(column: number): SparseOwnerIntervals | undefined {
    return this.columns.get(column);
  }

  add(columns: readonly number[], start: number, end: number, owner: number): void {
    for (const column of columns) {
      let rows = this.columns.get(column);

      if (!rows) {
        rows = new SparseOwnerIntervals();
        this.columns.set(column, rows);
      }

      rows.add(start, end, owner);
    }
  }

  release(owner: number, columns: readonly number[], start: number, end: number): void {
    for (const column of columns) this.columns.get(column)?.release(owner, start, end);
  }

  remove(owner: number, columns: readonly number[]): void {
    for (const column of columns) {
      const rows = this.columns.get(column);
      if (!rows) continue;

      rows.removeOwner(owner);
      if (rows.bandCount === 0) this.columns.delete(column);
    }
  }
}

interface VisibleWaitBand extends RowBand {
  startedAt: number;
}

/** Completed visible demand weighted by the number of rows it covered. */
export interface VisibleWaitSample {
  duration: number;
  rows: number;
}

class SparseVisibleWaits {
  private readonly bands: VisibleWaitBand[] = [];

  get bandCount(): number {
    return this.bands.length;
  }

  get rowCount(): number {
    let count = 0;
    for (const band of this.bands) count += band.end - band.start;
    return count;
  }

  appendCoverage(target: SparseIntervals): void {
    for (const band of this.bands) target.add(band.start, band.end);
  }

  atOrAfter(row: number): VisibleWaitBand | undefined {
    return band_at_or_after(this.bands, row);
  }

  addMissing(start: number, end: number, startedAt: number): void {
    if (start >= end) return;

    let cursor = start;
    let band = this.atOrAfter(start);

    while (cursor < end) {
      if (!band || band.start >= end) {
        this.insert(cursor, end, startedAt);
        return;
      }

      if (band.start > cursor) this.insert(cursor, Math.min(end, band.start), startedAt);
      cursor = Math.max(cursor, band.end);
      band = this.atOrAfter(cursor);
    }
  }

  discard(start: number, end: number): void {
    if (start >= end) return;

    const next: VisibleWaitBand[] = [];

    for (const band of this.bands) {
      if (band.end <= start || band.start >= end) {
        next.push(band);
        continue;
      }

      if (band.start < start) next.push({ ...band, end: start });
      if (band.end > end) next.push({ ...band, start: end });
    }

    this.bands.splice(0, this.bands.length, ...next);
  }

  complete(start: number, end: number, completedAt: number): VisibleWaitSample[] {
    const samples: VisibleWaitSample[] = [];

    for (const band of this.bands) {
      const overlap_start = Math.max(start, band.start);
      const overlap_end = Math.min(end, band.end);

      if (overlap_start < overlap_end) {
        samples.push({
          duration: Math.max(0, completedAt - band.startedAt),
          rows: overlap_end - overlap_start,
        });
      }
    }

    this.discard(start, end);

    return samples;
  }

  private insert(start: number, end: number, started_at: number): void {
    let index = 0;
    while (
      index < this.bands.length &&
      (this.bands[index]?.start ?? Number.POSITIVE_INFINITY) < start
    )
      index += 1;
    this.bands.splice(index, 0, { start, end, startedAt: started_at });
  }
}

/** Visible-demand timing grouped by physical column. */
export class SparseColumnVisibleWaits {
  private readonly columns = new Map<number, SparseVisibleWaits>();

  get bandCount(): number {
    let count = 0;
    for (const waits of this.columns.values()) count += waits.bandCount;
    return count;
  }

  get columnCount(): number {
    return this.columns.size;
  }

  get rowCount(): number {
    let count = 0;
    for (const waits of this.columns.values()) count += waits.rowCount;
    return count;
  }

  rowUnion(): SparseIntervals {
    const union = new SparseIntervals();
    for (const waits of this.columns.values()) waits.appendCoverage(union);
    return union;
  }

  clear(): void {
    this.columns.clear();
  }

  retain(columns: readonly number[], start: number, end: number, owners: SparseColumnOwners): void {
    const retained = new Set(columns);

    for (const [column, waits] of this.columns) {
      if (!retained.has(column)) {
        this.columns.delete(column);
        continue;
      }

      const owned = owners.rows(column);
      if (owned) {
        owned.forEachGap(0, start, (gap_start, gap_end) => waits.discard(gap_start, gap_end));
        owned.forEachGap(end, Number.MAX_SAFE_INTEGER, (gap_start, gap_end) =>
          waits.discard(gap_start, gap_end),
        );
      } else {
        waits.discard(0, start);
        waits.discard(end, Number.MAX_SAFE_INTEGER);
      }

      if (waits.bandCount === 0) this.columns.delete(column);
    }
  }

  addMissing(column: number, start: number, end: number, startedAt: number): void {
    if (start >= end) return;

    let waits = this.columns.get(column);
    if (!waits) {
      waits = new SparseVisibleWaits();
      this.columns.set(column, waits);
    }

    waits.addMissing(start, end, startedAt);
  }

  discard(columns: readonly number[], start: number, end: number): void {
    for (const column of columns) {
      const waits = this.columns.get(column);
      if (!waits) continue;

      waits.discard(start, end);
      if (waits.bandCount === 0) this.columns.delete(column);
    }
  }

  complete(
    columns: readonly number[],
    start: number,
    end: number,
    completedAt: number,
  ): VisibleWaitSample[] {
    const samples: VisibleWaitSample[] = [];

    for (const column of columns) {
      const waits = this.columns.get(column);
      if (!waits) continue;

      samples.push(...waits.complete(start, end, completedAt));
      if (waits.bandCount === 0) this.columns.delete(column);
    }

    return samples;
  }
}

function band_at_or_after<T extends RowBand>(bands: readonly T[], row: number): T | undefined {
  return bands[index_ending_after(bands, row)];
}

function index_ending_after(bands: readonly RowBand[], row: number): number {
  let low = 0;
  let high = bands.length;

  while (low < high) {
    const middle = (low + high) >>> 1;
    const band = bands[middle];
    if (band && band.end <= row) low = middle + 1;
    else high = middle;
  }

  return low;
}
