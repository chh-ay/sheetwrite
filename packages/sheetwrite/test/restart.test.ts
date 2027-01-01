import { expect, it, spyOn } from "bun:test";

import { Engine } from "#workbook/engine";
import { openWorkbook, type Reopened, Workbook } from "#workbook/workbook";

const SHEETS = [{ name: "Data", rowCount: 50, columnCount: 10 }];
const write = (target: string) => [
  { action: "writeCells" as const, target: `Data!${target}`, values: 1 },
];

/** Every public call that changes the workbook, and how often it did so here. */
const CHANGES: Readonly<Record<string, (workbook: Workbook) => Promise<unknown>>> = {
  edit: (workbook) => workbook.edit(write("A1")),
  editChosen: (workbook) =>
    workbook.editChosen({ chosenAt: workbook.moment, areSame: () => true }, () => write("A2")),
  undo: (workbook) => workbook.undo(),
  redo: (workbook) => workbook.redo(),
};

/** What only asks, or ends the workbook. */
const OTHERS = [
  "constructor",
  "sheets",
  "sheetWithId",
  "moment",
  "keepsPlacesSince",
  "editInTurn",
  "subscribe",
  "mergesOf",
  "currentRegion",
  "openReader",
  "closeReader",
  "view",
  "shortenNumbers",
  "close",
];

it("counts every change as missing after a stop, and names every public member", async () => {
  const members = Object.getOwnPropertyNames(Workbook.prototype);
  expect(members.toSorted()).toEqual([...Object.keys(CHANGES), ...OTHERS].toSorted());

  const sheets = SHEETS.map((sheet) => ({ ...sheet, id: "data" }));
  let engine: Engine;
  const open = async (): Promise<Engine> => {
    engine = await Engine.start();
    for (const sheet of sheets) engine.addSheet(sheet);
    return engine;
  };
  const writtenAt = new Date(2027, 0, 1, 22, 41);
  const workbook = new Workbook(await open(), { sheets, writtenAt, open });
  const told: Reopened[] = [];
  workbook.subscribe((reopened) => reopened && told.push(reopened));

  for (const change of Object.values(CHANGES)) await change(workbook);
  Reflect.set(engine!.store, "__wbg_ptr", 0xffff_fff0);
  using reported = spyOn(globalThis, "reportError").mockImplementation(() => undefined);
  const { status } = await workbook.edit(write("A3"));
  expect(status).toBe("refused");
  expect(reported).toHaveBeenCalledTimes(1);
  expect((await workbook.edit(write("A3"))).status).toBe("changed");
  expect(told).toEqual([{ writtenAt, missingCount: Object.keys(CHANGES).length }]);
  await workbook.close();
});

it("gives a wrong call back to its caller and keeps its engine", async () => {
  const workbook = await openWorkbook({ sheets: SHEETS });
  let hasReopened = false;
  workbook.subscribe((reopened) => (hasReopened ||= reopened !== undefined));
  await workbook.edit(write("A1"));
  const wrong = workbook.edit(1n as never);
  expect(wrong).rejects.toThrow();
  await wrong.catch(() => undefined);
  expect((await workbook.undo()).status).toBe("changed");
  expect(hasReopened).toBe(false);
  await workbook.close();
});
