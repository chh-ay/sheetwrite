// The part of formula help that every editor carries: it waits for the first
// formula and only then loads formula-help.ts, which holds the analysis, the
// function table and the DOM, so a grid that never edits a formula never
// downloads them. Until the chunk arrives, keys go to the editor.

import type { AssistDeps, FormulaEditorElement, FormulaHelp } from "./formula-help.js";
import { lazyModule } from "./lazy-module.js";
import type { Theme } from "./types/render.js";

const formula_help_module = lazyModule(() => import("./formula-help.js"));

/**
 * Formula help for one editor: attached to a field while it is edited, and
 * detached on teardown.
 */
export class FormulaAssist {
  private readonly deps: AssistDeps;
  private help: FormulaHelp | null = null;
  private field: FormulaEditorElement | null = null;
  private theme: Theme | null = null;

  constructor(deps: AssistDeps) {
    this.deps = deps;
  }

  get isOpen(): boolean {
    return this.help?.isOpen ?? false;
  }

  /** Bind to an editor field and show help for its text. */
  attach(field: FormulaEditorElement, theme: Theme | null): void {
    this.field = field;
    this.theme = theme;
    if (this.help !== null) this.help.attach(field, theme);
    else this.update();
  }

  /** Release the field, close the help and clear the reference colours. */
  detach(): void {
    this.help?.detach();
    this.field = null;
    this.theme = null;
  }

  /** Show help for the field's current text; the first formula loads the help chunk. */
  update(): void {
    if (this.help !== null) {
      this.help.update();
      return;
    }

    if (this.field?.value.startsWith("=") === true) void this.load();
  }

  /** List every function at the caret of the attached field, before a name is typed. */
  listFunctions(): void {
    void this.load().then((help) => help.listFunctions());
  }

  /** Keys for the open function list; false while the help is not loaded. */
  handleKeyDown(event: KeyboardEvent): boolean {
    return this.help?.handleKeyDown(event) ?? false;
  }

  /** Follow the field after it moves; called by the editor on scroll. */
  reposition(): void {
    this.help?.reposition();
  }

  /**
   * Load the help chunk and make this editor's help once it arrives. A failed
   * load is retried by the next formula edit; the rejection stays observable
   * to the host.
   */
  private load(): Promise<FormulaHelp> {
    return formula_help_module.load().then(({ FormulaHelp: FormulaHelpClass }) => {
      if (this.help === null) {
        this.help = new FormulaHelpClass(this.deps);
        if (this.field !== null) this.help.attach(this.field, this.theme);
      }
      return this.help;
    });
  }
}
