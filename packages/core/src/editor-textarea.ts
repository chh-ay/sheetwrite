/** Explicit lines an editor shows before it scrolls vertically. */
export const MAX_VISIBLE_EDITOR_LINES = 8;

/**
 * Marks a field that edits the same draft as the cell editor, such as a
 * formula bar. Focus moving from the cell editor into one keeps the edit open.
 */
export const EDIT_SURFACE_ATTRIBUTE = "data-sheetwrite-edit-surface";

/** Explicit lines of an editor's text, which set its height (see {@link sizeEditorTextarea}). */
export function editorLineCount(text: string): number {
  let lines = 1;
  for (let index = text.indexOf("\n"); index !== -1; index = text.indexOf("\n", index + 1)) {
    lines++;
  }
  return lines;
}

/** Shared newline handling for the cell editor and detached formula bar. */
export function insertEditorLineBreak(event: KeyboardEvent, field: HTMLTextAreaElement): boolean {
  if (event.key !== "Enter" || !event.altKey || event.ctrlKey || event.metaKey) return false;
  event.preventDefault();
  if (!field.readOnly) {
    field.setRangeText("\n", field.selectionStart, field.selectionEnd, "end");
    field.dispatchEvent(new Event("input", { bubbles: true }));
  }
  return true;
}

/** The vertical box of an editor field. It changes only with the field's styles. */
interface EditorFieldMetrics {
  readonly lineHeight: number;
  /** Top and bottom padding and borders. */
  readonly inset: number;
  /** Top and bottom borders. */
  readonly borders: number;
}

/** Null when the line height is not a length (`normal`). */
function read_editor_field_metrics(field: HTMLTextAreaElement): EditorFieldMetrics | null {
  const style = getComputedStyle(field);
  const line_height = Number.parseFloat(style.lineHeight);
  if (!Number.isFinite(line_height)) return null;
  const border_top = Number.parseFloat(style.borderTopWidth);
  const border_bottom = Number.parseFloat(style.borderBottomWidth);
  const inset =
    Number.parseFloat(style.paddingTop) +
    Number.parseFloat(style.paddingBottom) +
    border_top +
    border_bottom;
  return { lineHeight: line_height, inset, borders: border_top + border_bottom };
}

/**
 * The height that shows `lines` explicit lines, up to eight, and never less
 * than `minimum_height`. Past eight lines the field scrolls.
 */
function editor_textarea_height(
  lines: number,
  minimum_height: number,
  metrics: EditorFieldMetrics,
): number {
  return Math.max(
    minimum_height,
    Math.min(MAX_VISIBLE_EDITOR_LINES, lines) * metrics.lineHeight + metrics.inset,
  );
}

/**
 * Keep explicit lines visible, with scrolling after eight lines, and room for
 * a classic horizontal scrollbar under the last line. No soft wrapping. Reads
 * the field's computed style and its box: the formula bar sizes this way. The
 * field's CSS min-height keeps it at least one control high.
 */
export function sizeEditorTextarea(field: HTMLTextAreaElement): void {
  const metrics = read_editor_field_metrics(field);
  if (metrics === null) return;
  const height = editor_textarea_height(editorLineCount(field.value), 0, metrics);
  field.style.height = `${height}px`;
  // Classic scrollbars consume a line's space; overlay scrollbars do not.
  const scrollbar_height = field.offsetHeight - field.clientHeight - metrics.borders;
  if (scrollbar_height > 0) field.style.height = `${height + scrollbar_height}px`;
}

/**
 * Show the wrapped lines of a field whose text wraps: at least `minimumLines`,
 * and up to eight before it scrolls.
 */
export function sizeWrappedTextarea(field: HTMLTextAreaElement, minimumLines: number): void {
  const metrics = read_editor_field_metrics(field);
  if (metrics === null) return;

  const minimum_height = editor_textarea_height(minimumLines, 0, metrics);
  field.style.height = `${minimum_height}px`;

  const padding = metrics.inset - metrics.borders;
  const lines = Math.round((field.scrollHeight - padding) / metrics.lineHeight);
  field.style.height = `${editor_textarea_height(lines, minimum_height, metrics)}px`;
}
