import { beforeAll, describe, expect, test } from "bun:test";

import table from "../../../test/conformance/undo-past-peer-edits.json" with { type: "json" };
import { DocumentController } from "../src/document-controller.js";
import { initSheetwrite, SheetwriteStore } from "../src/index.js";
import type { DocumentOp } from "../src/types/document.js";

interface EditCase {
  name: string;
  /** What the document holds before the edit. */
  before: DocumentOp[];
  edit: DocumentOp[];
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

  describe.each(Object.entries(peers))("that %s", (_peer, peer) => {
    test.each(edits.map((edit): [string, EditCase] => [edit.name, edit]))(
      "%s",
      (_name, { before, edit }) => {
        const without = open_document(before);
        without.peer_edits(peer);
        const undone = without.saved();
        without.close();

        const { controller, peer_edits, saved, close } = open_document(before);
        expect(controller.commit(edit, "api").status).toBe("applied");
        peer_edits(peer);
        const redone = saved();

        controller.undo();
        expect(saved()).toEqual(undone);
        controller.redo();
        expect(saved()).toEqual(redone);
        controller.undo();
        expect(saved()).toEqual(undone);

        close();
      },
    );
  });
});
