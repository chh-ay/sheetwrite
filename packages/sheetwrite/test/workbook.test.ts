import { expect, it } from "bun:test";

import type { EditOptions } from "#workbook/types";
import { openWorkbook } from "#workbook/workbook";

const typeInto = (target: string) => [{ action: "enterText" as const, target, text: "1" }];

const withoutOwnStep: Readonly<Record<string, (insertedAt: number) => EditOptions>> = {
  "an edit that completes it": (insertedAt) => ({ completes: insertedAt }),
  "an edit with permissions": () => ({ permissions: ["admin"] }),
};

for (const [name, optionsOf] of Object.entries(withoutOwnStep)) {
  it(`knows that an undo moves cells back, also after ${name}`, async () => {
    const workbook = await openWorkbook({
      sheets: [{ name: "Data", rowCount: 50, columnCount: 10 }],
    });
    await workbook.edit(typeInto("Data!B10"));
    const inserted = await workbook.edit([{ action: "insertCells", target: "Data!3:4" }]);
    const { status } = await workbook.edit(typeInto("Data!F20"), optionsOf(inserted.localRevision));
    expect(status).toBe("changed");

    const chosenAt = workbook.revision;
    for (let step = 0; step < 3 && workbook.keepsPlacesSince(chosenAt); step++) {
      const undone = await workbook.undo();
      if (undone.movedCells.length > 0) break;
    }
    expect(workbook.keepsPlacesSince(chosenAt)).toBe(false);
    await workbook.close();
  });
}

it("knows that an undo of typing moves nothing", async () => {
  const workbook = await openWorkbook({
    sheets: [{ name: "Data", rowCount: 50, columnCount: 10 }],
  });
  await workbook.edit([{ action: "insertCells", target: "Data!3:4" }]);
  await workbook.edit(typeInto("Data!B10"));
  const chosenAt = workbook.revision;
  await workbook.undo();
  expect(workbook.keepsPlacesSince(chosenAt)).toBe(true);
  await workbook.undo();
  expect(workbook.keepsPlacesSince(chosenAt)).toBe(false);
  await workbook.close();
});
