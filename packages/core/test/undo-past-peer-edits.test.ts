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
  /** Peers' edits for this case alone. */
  morePeers?: Record<string, DocumentOp>;
  /** Peers' edits that need something the steps removed. */
  impossibleAfter?: string[];
  /**
   * The same peers' edits in the document without the steps, where that is another place: a
   * deleted row is the same row wherever the steps moved it, and new rows stay beside the row
   * that they were inserted above.
   */
  peerWithout?: Record<string, DocumentOp>;
  /** Peers' edits that this undo gets wrong; the undo of the Rust document must get them right. */
  failsInTypeScript?: string[];
}

// JSON widens each `op` to a string.
const { peers, edits } = table as unknown as {
  peers: Record<string, DocumentOp>;
  edits: EditCase[];
};

const ROWS = 14;
const KEYS = ["a", "b", "c", "d"];

/** The sheets Data and Other, whose cells hold ten times their row plus their column. */
function open_document(before: readonly DocumentOp[], messages?: string[]) {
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
      if (!messages) throw new Error(`Rejected: ${JSON.stringify(issues)}`);
      messages.push(...issues.map(({ message }) => message));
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

function compare({ before, steps }: EditCase, peer: DocumentOp, peer_without: DocumentOp): void {
  const without = open_document(before);
  without.peer_edits(peer_without);
  const undone = without.saved();
  without.close();

  const { controller, peer_edits, saved, close } = open_document(before);
  for (const step of steps) expect(controller.commit(step, "api").status).toBe("applied");
  peer_edits(peer);
  const redone = saved();

  for (const [turn, state] of [undone, redone, undone].entries()) {
    for (const _ of steps) controller[turn === 1 ? "redo" : "undo"]();
    expect(saved()).toEqual(state);
  }

  close();
}

describe("undo and redo after a peer's edit", () => {
  beforeAll(async () => {
    await initSheetwrite();
  });

  describe.each(edits.map((edit): [string, EditCase] => [edit.name, edit]))("%s", (_name, edit) => {
    for (const [peer_name, peer] of Object.entries({ ...peers, ...edit.morePeers })) {
      if (edit.impossibleAfter?.includes(peer_name)) continue;

      const run = edit.failsInTypeScript?.includes(peer_name) ? test.failing : test;
      run(`a peer ${peer_name}`, () => {
        compare(edit, peer, edit.peerWithout?.[peer_name] ?? peer);
      });
    }
  });
});

/** My edits that move cells, with the peers' edits that leave them no exact place. */
const taken_apart = edits
  .filter(({ steps }) =>
    steps.some((step) => step.some(({ op }) => /^move(Rows|Columns|Cells)$/u.test(op))),
  )
  .flatMap((edit) =>
    (edit.failsInTypeScript ?? []).map((peer): [string, string, EditCase] => [
      edit.name,
      peer,
      edit,
    ]),
  );

test.each(taken_apart)(
  "%s: once a peer %s, undo changes nothing and says so",
  (_name, peer, { before, steps, morePeers: more_peers }) => {
    const messages: string[] = [];
    const { controller, peer_edits, saved, close } = open_document(before, messages);
    for (const step of steps) expect(controller.commit(step, "api").status).toBe("applied");
    peer_edits((more_peers?.[peer] ?? peers[peer])!);
    const state = saved();

    for (const _ of steps) controller.undo();
    expect(saved()).toEqual(state);
    expect(messages).toHaveLength(1);
    expect(messages[0]).toContain("because someone else moved the same cells");
    expect(controller.canUndo).toBe(false);

    close();
  },
);
