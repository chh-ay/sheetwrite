import { expect, it, spyOn } from "bun:test";

import { Engine } from "#workbook/engine";
import { openWorkbook, type Reopened, Workbook } from "#workbook/workbook";

const SHEETS = [{ name: "Data", rowCount: 50, columnCount: 10 }];
const write = (target: string) => [
  { action: "writeCells" as const, target: `Data!${target}`, values: 1 },
];

/** Every public call that changes the workbook, and how many changes are missing after a stop. */
const CHANGES: Readonly<Record<string, [(workbook: Workbook) => Promise<unknown>, number]>> = {
  edit: [(workbook) => workbook.edit(write("A1")), 1],
  editChosen: [
    (workbook) =>
      workbook.editChosen({ chosenAt: workbook.moment, areSame: () => true }, () => write("A2")),
    2,
  ],
  undo: [(workbook) => workbook.undo(), 1],
  redo: [(workbook) => workbook.redo(), 2],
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

const WRITTEN_AT = new Date(2027, 0, 1, 22, 41);

/** A workbook whose engine can be stopped, and what it has told about that. */
async function openStoppable() {
  const sheets = SHEETS.map((sheet) => ({ ...sheet, id: "data" }));
  const engines: Engine[] = [];
  const open = async (): Promise<Engine> => {
    const engine = await Engine.start();
    for (const sheet of sheets) engine.addSheet(sheet);
    engines.push(engine);
    return engine;
  };
  const workbook = new Workbook(await open(), { sheets, writtenAt: WRITTEN_AT, open });
  const told: Reopened[] = [];
  workbook.subscribe((reopened) => reopened && told.push(reopened));
  const stop = () => Reflect.set(engines.at(-1)!.store, "__wbg_ptr", 0xffff_fff0);
  return { workbook, engines, told, stop };
}

it("names every public member, so that no change can get lost in silence", () => {
  const members = Object.getOwnPropertyNames(Workbook.prototype);
  expect(members.toSorted()).toEqual([...Object.keys(CHANGES), ...OTHERS].toSorted());
});

for (const [last, [, missingCount]] of Object.entries(CHANGES)) {
  it(`tells how many changes are missing when the engine stops after ${last}`, async () => {
    using reported = spyOn(globalThis, "reportError").mockImplementation(() => undefined);
    const { workbook, told, stop } = await openStoppable();
    for (const [name, [change]] of Object.entries(CHANGES)) {
      await change(workbook);
      if (name === last) break;
    }
    stop();
    expect((await workbook.edit(write("A3"))).status).toBe("refused");
    expect(reported).toHaveBeenCalledTimes(1);
    expect((await workbook.edit(write("A3"))).status).toBe("changed");
    expect(told).toEqual([{ writtenAt: WRITTEN_AT, missingCount }]);
    await workbook.close();
  });
}

it("isn't opened for ever when each engine still gives a picture before it stops", async () => {
  using _reported = spyOn(globalThis, "reportError").mockImplementation(() => undefined);
  const { workbook, engines, told, stop } = await openStoppable();
  const reader = workbook.openReader();
  workbook.subscribe((reopened) => {
    if (reopened) expect(workbook.view(reader, "data", Uint32Array.of(1, 1, 0, 0))).not.toBeNull();
    stop();
    workbook.mergesOf("data");
  });
  await workbook.edit(write("A1"));
  for (let turn = 0; turn < 20; turn += 1) await workbook.edit([]);
  expect(engines.length).toBeLessThan(6);
  expect(told.at(-1)!.writtenAt).toBeNull();
  expect((await workbook.edit(write("A1"))).status).toBe("refused");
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
