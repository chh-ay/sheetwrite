import { beforeAll, describe, expect, test } from "bun:test";

import table from "../../../test/conformance/undo-past-peer-edits.json" with { type: "json" };
import { DocumentController } from "../src/document-controller.js";
import { initSheetwrite, SheetwriteStore } from "../src/index.js";
import type { DocumentOp } from "../src/types/document.js";

interface EditCase {
  name: string;
  /** What the document holds before the edit. */
  before: DocumentOp[];
  /** The user's undo steps, in order. */
  steps: DocumentOp[][];
  /** Peers' edits that need something the steps removed. */
  impossibleAfter?: string[];
}

// JSON widens each `op` to a string.
const { peers, edits } = table as unknown as {
  peers: Record<string, DocumentOp>;
  edits: EditCase[];
};

const ROWS = 14;
const KEYS = ["a", "b", "c", "d"];

/** The sheets Data and Other, whose cells hold ten times their row plus their column. */
function open_document(before: readonly DocumentOp[]) {
  const store = new SheetwriteStore({
    activeSheet: "data",
    sheets: ["Data", "Other"].map((name) => ({
      id: name.toLowerCase(),
      name,
      rowCount: ROWS,
      columns: KEYS.map((key) => ({ key, header: key, width: 80, type: "number" as const })),
    })),
  });
  const cells = ["data", "other"].flatMap((sheet) =>
    Array.from({ length: ROWS * KEYS.length }, (_, index): DocumentOp => {
      const row = Math.floor(index / KEYS.length);
      const col = index % KEYS.length;
      const value = { kind: "literal" as const, value: row * 10 + col };
      return { op: "set", addr: { sheet, row, col }, value };
    }),
  );
  store.applyTransaction({ patches: cells });

  if (before.length > 0) {
    expect(store.applyTransaction({ patches: [...before] }).status).toBe("applied");
  }

  const controller = new DocumentController({
    store,
    readOnly: () => false,
    epoch: () => 0,
    materializeVirtualColumns: (patches) => patches,
    onMutationRejected: (issues) => {
      throw new Error(`Rejected: ${JSON.stringify(issues)}`);
    },
    onHistoryApplied: () => {},
  });

  return {
    controller,
    peer_edits: (operation: DocumentOp) => {
      expect(controller.applyRemoteOperations([operation]).status).toBe("applied");
    },
    saved: () => store.exportSnapshot(),
    close: () => {
      controller.destroy();
      store.dispose();
    },
  };
}

describe("undo and redo after a peer's edit", () => {
  beforeAll(async () => {
    await initSheetwrite();
  });

  describe.each(Object.entries(peers))("that %s", (peer_name, peer) => {
    const possible = edits.filter((edit) => !edit.impossibleAfter?.includes(peer_name));

    test.each(possible.map((edit): [string, EditCase] => [edit.name, edit]))(
      "%s",
      (_name, { before, steps }) => {
        const without = open_document(before);
        without.peer_edits(peer);
        const undone = without.saved();
        without.close();

        const { controller, peer_edits, saved, close } = open_document(before);
        for (const step of steps) expect(controller.commit(step, "api").status).toBe("applied");
        peer_edits(peer);
        const redone = saved();

        const states = [undone, redone, undone];
        for (const [turn, state] of states.entries()) {
          for (const _ of steps) controller[turn === 1 ? "redo" : "undo"]();
          expect(saved()).toEqual(state);
        }

        close();
      },
    );
  });
});
