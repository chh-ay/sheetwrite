import { movedCellBounds, patchSheetId, pivotWrittenRange } from "../operation-facts.js";
import { restoreBlockFacts } from "../restore-block.js";
import type { CellValue } from "../types/cell.js";
import type { Range, SheetId } from "../types/coordinates.js";
import type {
  CommitReason,
  DataValidationRule,
  DocumentOp,
  MutationIssue,
  MutationPolicyMode,
  ProtectedRange,
  ProtectionDecision,
  ProtectionResolver,
  Sheet,
} from "../types/document.js";
import type { PivotDefinition } from "../types/pivot.js";
import {
  ValidationBudgetError,
  validationAccepts,
  validationIssueMessage,
  type ValidationReads,
} from "../validation-rule.js";
import { ListDrafts } from "./list-drafts.js";
import { ProtectionIndex } from "./protection-index.js";
import {
  cellRange,
  fullSheetRange,
  normalizedRange,
  rangeContains,
  rangesIntersect,
} from "./ranges.js";
import { isRowSliceable, markRowSlice, RowSlicer, type RowSliceableOp } from "./row-slices.js";
import type { SheetRegistry } from "./sheet-registry.js";

export interface MutationPolicyResult {
  readonly patches: DocumentOp[];
  readonly warnings: MutationIssue[];
  readonly rejections: MutationIssue[];
}

/** Rendered pivot output rectangles on one sheet. */
export type PivotOutputProvider = (sheet: SheetId) => ReadonlyArray<{ id: string; range: Range }>;

/**
 * Decides from workbook metadata which operations of a transaction may apply.
 * It does not write to the store or emit events.
 */
export class StoreMutationPolicy {
  /**
   * An index per list of protected ranges. The store replaces a sheet's list
   * rather than change it, and a transaction's draft drops its index when it
   * changes, so an index stays valid for as long as its list is in use.
   */
  private readonly protection_indexes = new WeakMap<readonly ProtectedRange[], ProtectionIndex>();

  constructor(
    private readonly sheets: SheetRegistry,
    private readonly pivotOutputs: PivotOutputProvider = () => [],
    /** Formula results and list sources for rules that need them, built on first use. */
    private readonly reads?: () => ValidationReads,
    /**
     * Why a local `setPivot` of this definition is refused, such as Excel's
     * "PivotTable field name already exists.", or undefined.
     */
    private readonly pivotRefusal: (pivot: PivotDefinition) => string | undefined = () => undefined,
  ) {}

  /**
   * The transaction's operations that may apply, and the issues they raise.
   * Its validation is one check of {@link ValidationReads}: each list source
   * is read once, and when the check runs out of its budget the whole
   * transaction is refused with a `resource-limit` issue.
   */
  evaluate(
    patches: readonly DocumentOp[],
    commitReason: CommitReason,
    resolver: ProtectionResolver | undefined,
    mode: MutationPolicyMode,
  ): MutationPolicyResult {
    const reads = this.reads?.();
    if (!reads) return this.evaluate_checked(patches, commitReason, resolver, mode);
    try {
      return reads.check(() => this.evaluate_checked(patches, commitReason, resolver, mode));
    } catch (error) {
      if (!(error instanceof ValidationBudgetError)) throw error;
      return {
        patches: [],
        warnings: [],
        rejections: [
          {
            kind: "resource-limit",
            severity: "error",
            resource: "validation-checks",
            actual: error.spent,
            max: error.budget,
            message: "Data validation of this change needs too much work; nothing was changed",
          },
        ],
      };
    }
  }

  private evaluate_checked(
    patches: readonly DocumentOp[],
    commit_reason: CommitReason,
    resolver: ProtectionResolver | undefined,
    mode: MutationPolicyMode,
  ): MutationPolicyResult {
    const allowed: DocumentOp[] = [];
    const warnings: MutationIssue[] = [];
    const rejections: MutationIssue[] = [];
    // A sheet's own lists until an operation of this transaction changes one;
    // the change makes a draft, so the sheet's list is never written.
    const drafts = new ListDrafts();
    const rules_by_sheet = new Map<SheetId, readonly DataValidationRule[]>();
    const protections_by_sheet = new Map<SheetId, readonly ProtectedRange[]>();
    let pivots_by_sheet: Map<SheetId, PivotDefinition[]> | undefined;
    const pivots_for = (sheet: SheetId): PivotDefinition[] => {
      pivots_by_sheet ??= new Map();
      let pivots = pivots_by_sheet.get(sheet);
      if (!pivots) {
        pivots = [...(this.sheet(sheet)?.pivots ?? [])];
        pivots_by_sheet.set(sheet, pivots);
      }

      return pivots;
    };

    const rules_for = (sheet: SheetId): readonly DataValidationRule[] =>
      rules_by_sheet.get(sheet) ?? this.sheets.find(sheet)?.validationRules ?? [];

    const protections_for = (sheet: SheetId): readonly ProtectedRange[] =>
      protections_by_sheet.get(sheet) ?? this.sheets.find(sheet)?.protectedRanges ?? [];

    const outputs_by_sheet = new Map<SheetId, ReadonlyArray<{ id: string; range: Range }>>();
    const pivot_outputs_for = (sheet: SheetId): ReadonlyArray<{ id: string; range: Range }> => {
      let outputs = outputs_by_sheet.get(sheet);
      if (!outputs) {
        outputs = this.pivotOutputs(sheet);
        outputs_by_sheet.set(sheet, outputs);
      }

      return outputs;
    };

    for (let operation_index = 0; operation_index < patches.length; operation_index++) {
      const patch = patches[operation_index]!;
      // A fill under many rules can raise millions of issues: they are joined
      // and copied without spreading them into arguments, which overflows the stack.
      let patch_issues: MutationIssue[] = [];
      let retry_ranges: ProtectedRange[] = [];
      const sheet_id = patchSheetId(patch);
      if (sheet_id) {
        const protection = this.protection_issues(
          patch,
          operation_index,
          commit_reason,
          protections_for(sheet_id),
          resolver,
        );
        retry_ranges = protection.retry;
        patch_issues = patch_issues.concat(
          protection.issues,
          // A paste or a fill lands its values as in Excel, whose validation
          // checks typed entries only (`paste.keepValidation` checks in the
          // grid), and undo and redo return to a document that was already allowed.
          commit_reason === "paste" ||
            commit_reason === "fill" ||
            commit_reason === "undo" ||
            commit_reason === "redo"
            ? []
            : this.validation_issues(patch, operation_index, rules_for(sheet_id)),
          this.pivot_output_issues(
            patch,
            operation_index,
            commit_reason,
            sheet_id,
            pivot_outputs_for,
            pivots_for,
          ),
        );
      }
      // History replays what was already allowed.
      const pivot_refusal =
        patch.op === "setPivot" &&
        commit_reason !== "undo" &&
        commit_reason !== "redo" &&
        commit_reason !== "restore"
          ? this.pivotRefusal(patch.pivot)
          : undefined;
      if (pivot_refusal !== undefined) {
        patch_issues = patch_issues.concat({
          kind: "invalid-operation",
          severity: "error",
          operationIndex: operation_index,
          message: pivot_refusal,
        });
      }

      // Only a refusal that comes from "retry-rows" answers alone can be
      // narrowed to rows; any other error refuses the whole operation.
      if (
        resolver &&
        retry_ranges.length > 0 &&
        isRowSliceable(patch) &&
        patch_issues.every(
          (issue) =>
            issue.severity === "warning" ||
            (issue.kind === "protection" &&
              retry_ranges.some((range) => range.id === issue.protectedRangeId)),
        )
      ) {
        const rows = this.retry_rows(patch, operation_index, commit_reason, retry_ranges, resolver);
        for (const issue of patch_issues) {
          if (issue.severity !== "warning") continue;
          if (issue.kind !== "validation" || !rows.denied(issue.addr.row)) warnings.push(issue);
        }
        for (const issue of rows.rejections) rejections.push(issue);
        if (rows.rejections.length === 0) allowed.push(patch);
        else for (const slice of rows.slices) allowed.push(slice);
        continue;
      }

      let rejected = false;
      for (const issue of patch_issues) {
        if (issue.severity === "warning") {
          warnings.push(issue);
        } else {
          rejections.push(issue);
          rejected = true;
        }
      }
      if (rejected) continue;

      allowed.push(patch);

      if (patch.op === "setValidationRule") {
        rules_by_sheet.set(patch.sheet, drafts.upsert(rules_for(patch.sheet), patch.rule));
      } else if (patch.op === "removeValidationRule") {
        rules_by_sheet.set(
          patch.sheet,
          rules_for(patch.sheet).filter((rule) => rule.id !== patch.id),
        );
      } else if (patch.op === "setProtectedRange") {
        const ranges = drafts.upsert(protections_for(patch.sheet), patch.protectedRange);
        // The draft changed in place, so an index built for it is stale.
        this.protection_indexes.delete(ranges);
        protections_by_sheet.set(patch.sheet, ranges);
      } else if (patch.op === "removeProtectedRange") {
        protections_by_sheet.set(
          patch.sheet,
          protections_for(patch.sheet).filter((range) => range.id !== patch.id),
        );
      } else if (patch.op === "setPivot") {
        const pivots = pivots_for(patch.sheet);
        const index = pivots.findIndex((pivot) => pivot.id === patch.pivot.id);
        if (index < 0) pivots.push(patch.pivot);
        else pivots[index] = patch.pivot;
      } else if (patch.op === "removePivot") {
        const pivots = pivots_for(patch.sheet);
        const index = pivots.findIndex((pivot) => pivot.id === patch.id);
        if (index >= 0) pivots.splice(index, 1);
      }
    }

    return {
      patches: mode === "atomic" && rejections.length > 0 ? [] : allowed,
      warnings,
      rejections,
    };
  }

  /**
   * Pivot output is derived, so a local value write into it is refused, and
   * so is a pivot anchored on another pivot's anchor or in its output, as
   * in Excel. Dashboard pivots write no cells, so they never collide. Undo
   * and redo replay recorded history and stay exempt; the engine then shows
   * the collision as #SPILL!.
   */
  private pivot_output_issues(
    patch: DocumentOp,
    operation_index: number,
    commit_reason: CommitReason,
    sheet_id: SheetId,
    outputs_for: (sheet: SheetId) => ReadonlyArray<{ id: string; range: Range }>,
    pivots_for: (sheet: SheetId) => readonly PivotDefinition[],
  ): MutationIssue[] {
    if (commit_reason === "undo" || commit_reason === "redo") return [];
    const sheet = this.sheet(sheet_id);
    if (sheet?.kind === "dashboard") return [];
    if (patch.op !== "setPivot" && !sheet?.pivots?.length) return [];

    const pivots = pivots_for(sheet_id);
    if (patch.op === "setPivot") {
      const id = patch.pivot.id;
      const anchor = { sheet: sheet_id, ...patch.pivot.anchor };
      const others = pivots.filter((candidate) => candidate.id !== id);
      const shared = others.find(
        (other) => other.anchor.row === anchor.row && other.anchor.col === anchor.col,
      );
      // Outputs were read before the batch; only a pivot still on the sheet blocks.
      const covering =
        shared === undefined
          ? outputs_for(sheet_id).find(
              (output) =>
                rangeContains(output.range, anchor) &&
                others.some((other) => other.id === output.id),
            )
          : { id: shared.id, range: cellRange({ sheet: sheet_id, ...shared.anchor }) };
      return covering ? [pivot_overlap_issue(covering.id, covering.range, operation_index)] : [];
    }

    const written = pivotWrittenRange(patch);
    if (!written) return [];

    // Outputs were read before the batch; one an earlier patch removed no longer blocks.
    const blocked = outputs_for(sheet_id).find(
      (output) =>
        rangesIntersect(output.range, written) && pivots.some((pivot) => pivot.id === output.id),
    );
    return blocked ? [pivot_output_issue(blocked.id, blocked.range, operation_index)] : [];
  }

  private protection_issues(
    patch: DocumentOp,
    operation_index: number,
    commit_reason: CommitReason,
    protected_ranges: readonly ProtectedRange[],
    resolver: ProtectionResolver | undefined,
  ): { issues: MutationIssue[]; retry: ProtectedRange[] } {
    const issues: MutationIssue[] = [];
    const retry: ProtectedRange[] = [];
    if (protected_ranges.length === 0) return { issues, retry };
    const affected = this.affected_ranges(patch);
    if (affected.length === 0) return { issues, retry };

    let index = this.protection_indexes.get(protected_ranges);
    if (!index) {
      index = new ProtectionIndex(protected_ranges);
      this.protection_indexes.set(protected_ranges, index);
    }
    let touched: readonly ProtectedRange[];
    if (affected.length === 1) {
      touched = index.intersecting(affected[0]!);
    } else {
      // Issues keep the list's order whichever affected range meets a protected range.
      const hits = new Set(affected.flatMap((range) => index.intersecting(range)));
      touched = protected_ranges.filter((protected_range) => hits.has(protected_range));
    }

    const seen = new Set<string>();
    for (const protected_range of touched) {
      if (seen.has(protected_range.id)) continue;

      seen.add(protected_range.id);
      const decision = ask_resolver(resolver, protected_range, patch, commit_reason);
      if (decision === "retry-rows") retry.push(protected_range);
      if (decision !== "allow") {
        issues.push(
          protection_issue(
            protected_range,
            normalizedRange(protected_range.range),
            operation_index,
          ),
        );
      }
    }

    return { issues, retry };
  }

  /**
   * Ask each range that answered "retry-rows" about each row that `patch`
   * changes inside it. Returns the slices of the rows that every range allows,
   * and one issue for each run of rows that one range denies, with the run's
   * cells as its range: two ranges that deny the same row give two issues.
   */
  private retry_rows(
    patch: RowSliceableOp,
    operation_index: number,
    commit_reason: CommitReason,
    ranges: readonly ProtectedRange[],
    resolver: ProtectionResolver,
  ): { slices: DocumentOp[]; rejections: MutationIssue[]; denied: (row: number) => boolean } {
    const slicer = new RowSlicer(patch);
    const { bounds } = slicer;
    const targets = ranges.map((range) => normalizedRange(range.range));
    const denied_rows = new Uint8Array(bounds.end.row - bounds.start.row + 1);
    // The row where each range's current run of denied rows began, or -1.
    const run_starts = ranges.map(() => -1);
    const rejections: MutationIssue[] = [];
    const end_run = (index: number, end: number): void => {
      const start = run_starts[index]!;
      if (start < 0) return;
      run_starts[index] = -1;
      const target = targets[index]!;
      rejections.push(
        protection_issue(
          ranges[index]!,
          {
            sheet: bounds.sheet,
            start: { row: start, col: Math.max(bounds.start.col, target.start.col) },
            end: { row: end, col: Math.min(bounds.end.col, target.end.col) },
          },
          operation_index,
        ),
      );
    };

    for (let row = bounds.start.row; row <= bounds.end.row; row++) {
      const row_slice = slicer.writes(row) ? slicer.slice(row, row) : undefined;
      for (const [index, target] of targets.entries()) {
        if (!row_slice || row < target.start.row || row > target.end.row) {
          end_run(index, row - 1);
          continue;
        }
        markRowSlice(row_slice, patch);
        if (ask_resolver(resolver, ranges[index]!, row_slice, commit_reason) === "allow") {
          end_run(index, row - 1);
        } else {
          denied_rows[row - bounds.start.row] = 1;
          if (run_starts[index]! < 0) run_starts[index] = row;
        }
      }
    }
    for (const index of targets.keys()) end_run(index, bounds.end.row);

    const slices: DocumentOp[] = [];
    if (rejections.length > 0) {
      let start = -1;
      for (let row = bounds.start.row; row <= bounds.end.row + 1; row++) {
        const allowed = row <= bounds.end.row && denied_rows[row - bounds.start.row] === 0;
        if (allowed && start < 0) start = row;
        if (allowed || start < 0) continue;
        const slice = slicer.slice(start, row - 1);
        if (slice) {
          markRowSlice(slice, patch);
          slices.push(slice);
        }
        start = -1;
      }
    }

    return {
      slices,
      rejections,
      denied: (row) =>
        row >= bounds.start.row &&
        row <= bounds.end.row &&
        denied_rows[row - bounds.start.row] === 1,
    };
  }

  private affected_ranges(patch: DocumentOp): Range[] {
    switch (patch.op) {
      case "set":
      case "setNote":
        return [cellRange(patch.addr)];

      case "setRange":
      case "setBlock":
      case "restoreBlock":
      case "setRangeStyle":
      case "clearRange":
      case "permuteRows":
        return [normalizedRange(patch.range)];

      case "moveCells":
        return movedCellBounds(patch);

      case "addMerge":
      case "removeMerge":
        return [
          {
            sheet: patch.sheet,
            start: { row: patch.merge.r0, col: patch.merge.c0 },
            end: { row: patch.merge.r1, col: patch.merge.c1 },
          },
        ];

      case "setHyperlink":
        return [normalizedRange(patch.hyperlink.range)];

      case "removeHyperlink": {
        const hyperlink = this.sheet(patch.sheet)?.hyperlinks?.find(
          (candidate) => candidate.id === patch.id,
        );
        return hyperlink ? [normalizedRange(hyperlink.range)] : [];
      }

      case "setValidationRule":
        return [normalizedRange(patch.rule.range)];

      case "setColumn": {
        const sheet = this.sheet(patch.sheet);
        if (!sheet || sheet.rowCount === 0 || sheet.columns.length === 0) return [];
        return [
          {
            sheet: patch.sheet,
            start: { row: 0, col: patch.col },
            end: { row: sheet.rowCount - 1, col: patch.col },
          },
        ];
      }

      case "setRowMeta": {
        const sheet = this.sheet(patch.sheet);
        if (!sheet || sheet.rowCount === 0 || sheet.columns.length === 0) return [];
        return [
          {
            sheet: patch.sheet,
            start: { row: patch.row, col: 0 },
            end: { row: patch.row, col: sheet.columns.length - 1 },
          },
        ];
      }

      case "addRows":
      case "removeRows":
      case "moveRows":
      case "addColumns":
      case "removeColumns":
      case "moveColumns":
      case "removeSheet":
      case "renameSheet":
      case "moveSheet":
      case "setSheetVisibility": {
        const sheet = this.sheet(patch.sheet);
        if (!sheet || sheet.rowCount === 0 || sheet.columns.length === 0) return [];
        return [fullSheetRange(sheet)];
      }

      case "addSheet":
      case "addTable":
      case "updateTable":
      case "removeTable":
      case "setSheetMeta":
      case "removeValidationRule":
      case "setProtectedRange":
      case "removeProtectedRange":
      case "setNamedRange":
      case "removeNamedRange":
      case "setCalculation":
      case "setExternalLinks":
      case "setRelationship":
      case "removeRelationship":
      case "setMeasure":
      case "removeMeasure":
      case "setDateTable":
      case "removeDateTable":
      case "setCalculatedColumn":
      case "removeCalculatedColumn":
      case "setHierarchy":
      case "removeHierarchy":
      case "setQuery":
      case "removeQuery":
      case "setPivot":
      case "removePivot":
      case "setDashboardItem":
      case "removeDashboardItem":
      // A chart only reads its sources, so protection and validation never apply.
      case "setChart":
      case "removeChart":
      // A slicer writes no cell; its selection is the setPivot of its PivotTables.
      case "setSlicer":
      case "removeSlicer":
      // A picture writes no cell.
      case "addMedia":
      case "setPicture":
      case "removePicture":
        return [];

      default: {
        const unclassified: never = patch;
        return unclassified;
      }
    }
  }

  private sheet(id: SheetId): Sheet | undefined {
    return this.sheets.find(id);
  }

  private validation_issues(
    patch: DocumentOp,
    operation_index: number,
    rules: readonly DataValidationRule[],
  ): MutationIssue[] {
    if (rules.length === 0) return [];
    const issues: MutationIssue[] = [];

    if (patch.op === "set" && patch.value.kind === "literal") {
      for (const rule of rules) {
        if (
          rule.policy === "allow" ||
          !rangeContains(rule.range, patch.addr) ||
          validationAccepts(rule, patch.value.value, patch.addr, this.reads?.())
        ) {
          continue;
        }

        issues.push({
          kind: "validation",
          severity: rule.policy === "warn" ? "warning" : "error",
          ruleId: rule.id,
          addr: patch.addr,
          value: patch.value,
          operationIndex: operation_index,
          message: validationIssueMessage(rule),
        });
      }

      return issues;
    }

    if (patch.op === "setRange") {
      const range = normalizedRange(patch.range);
      // Cell offsets are only required to be non-negative, so the furthest
      // offset bounds the written area rather than the declared range end.
      let max_row_offset = 0;
      let max_col_offset = 0;
      for (const cell of patch.cells) {
        if (cell.rowOffset > max_row_offset) max_row_offset = cell.rowOffset;
        if (cell.colOffset > max_col_offset) max_col_offset = cell.colOffset;
      }

      const written: Range = {
        sheet: range.sheet,
        start: range.start,
        end: { row: range.end.row + max_row_offset, col: range.end.col + max_col_offset },
      };

      // A rule can only produce an issue for a cell inside its own range, so
      // rules that miss the written area are dropped before the cell loop.
      const candidates = rules.filter(
        (rule) => rule.policy !== "allow" && rangesIntersect(rule.range, written),
      );
      if (candidates.length === 0) return issues;
      for (const cell of patch.cells) {
        if (cell.value.kind !== "literal") continue;
        const addr = {
          sheet: range.sheet,
          row: range.start.row + cell.rowOffset,
          col: range.start.col + cell.colOffset,
        };

        for (const rule of candidates) {
          if (
            !rangeContains(rule.range, addr) ||
            validationAccepts(rule, cell.value.value, addr, this.reads?.())
          ) {
            continue;
          }

          issues.push({
            kind: "validation",
            severity: rule.policy === "warn" ? "warning" : "error",
            ruleId: rule.id,
            addr,
            value: cell.value,
            operationIndex: operation_index,
            message: validationIssueMessage(rule),
          });
        }
      }

      return issues;
    }

    if (patch.op === "clearRange") {
      const range = normalizedRange(patch.range);
      for (const rule of rules) {
        const rule_range = normalizedRange(rule.range);
        if (
          rule.policy === "allow" ||
          !rangesIntersect(range, rule_range) ||
          validationAccepts(rule, null)
        ) {
          continue;
        }

        const addr = {
          sheet: range.sheet,
          row: Math.max(range.start.row, rule_range.start.row),
          col: Math.max(range.start.col, rule_range.start.col),
        };

        issues.push({
          kind: "validation",
          severity: rule.policy === "warn" ? "warning" : "error",
          ruleId: rule.id,
          addr,
          value: { kind: "literal", value: null },
          operationIndex: operation_index,
          message: validationIssueMessage(rule),
        });
      }

      return issues;
    }

    if (patch.op !== "setBlock" && patch.op !== "restoreBlock") return issues;
    const { block, range: source_range } =
      patch.op === "restoreBlock" ? restoreBlockFacts(patch) : patch;
    const range = patch.op === "restoreBlock" ? source_range : normalizedRange(source_range);
    // Only literals are validated, as for `set` and `setRange`: formulas,
    // references and typed errors are not.
    const source_offsets = new Set(
      [...(block.formulas ?? []), ...(block.refs ?? []), ...(block.errors ?? [])].map(
        ([offset]) => offset,
      ),
    );
    for (const rule of rules) {
      if (rule.policy === "allow" || rule.range.sheet !== range.sheet) continue;
      const rule_range = normalizedRange(rule.range);
      const row_start = Math.max(range.start.row, rule_range.start.row);
      const row_end = Math.min(range.end.row, rule_range.end.row);
      const col_start = Math.max(range.start.col, rule_range.start.col);
      const col_end = Math.min(range.end.col, rule_range.end.col);
      if (row_start > row_end || col_start > col_end) continue;

      for (let row = row_start; row <= row_end; row++) {
        const row_offset = (row - range.start.row) * block.colCount;
        for (let col = col_start; col <= col_end; col++) {
          const offset = row_offset + col - range.start.col;
          if (source_offsets.has(offset)) continue;
          const scalar = block.values[offset] ?? null;
          const addr = { sheet: range.sheet, row, col };
          if (validationAccepts(rule, scalar, addr, this.reads?.())) continue;
          const value: CellValue = { kind: "literal", value: scalar };
          issues.push({
            kind: "validation",
            severity: rule.policy === "warn" ? "warning" : "error",
            ruleId: rule.id,
            addr: { sheet: range.sheet, row, col },
            value,
            operationIndex: operation_index,
            message: validationIssueMessage(rule),
          });
        }
      }
    }

    return issues;
  }
}

function pivot_output_issue(
  pivot_id: string,
  range: Range,
  operation_index: number,
): MutationIssue {
  return {
    kind: "pivot-output",
    severity: "error",
    pivotId: pivot_id,
    range,
    operationIndex: operation_index,
    message: `Pivot table "${pivot_id}" owns these cells`,
  };
}

/** Excel's refusal of a pivot placed on another pivot's anchor or in its output. */
const PIVOT_OVERLAP_MESSAGE = "A PivotTable report cannot overlap another PivotTable report.";

function pivot_overlap_issue(
  pivot_id: string,
  range: Range,
  operation_index: number,
): MutationIssue {
  return {
    ...pivot_output_issue(pivot_id, range, operation_index),
    message: PIVOT_OVERLAP_MESSAGE,
  };
}

/** The resolver's answer; no resolver, or one that throws, denies. */
function ask_resolver(
  resolver: ProtectionResolver | undefined,
  protected_range: ProtectedRange,
  operation: DocumentOp,
  commit_reason: CommitReason,
): ProtectionDecision {
  try {
    return (
      resolver?.({ protectedRange: protected_range, operation, commitReason: commit_reason }) ??
      "deny"
    );
  } catch {
    return "deny";
  }
}

function protection_issue(
  protected_range: ProtectedRange,
  range: Range,
  operation_index: number,
): MutationIssue {
  return {
    kind: "protection",
    severity: "error",
    protectedRangeId: protected_range.id,
    range,
    operationIndex: operation_index,
    message: protected_range.label
      ? `Protected range "${protected_range.label}" denied this mutation`
      : `Protected range "${protected_range.id}" denied this mutation`,
  };
}
