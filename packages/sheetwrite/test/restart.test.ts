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
  "inputText",
  "currentRegion",
  "dataEdge",
  "lastFilledCell",
  "openReader",
  "closeReader",
  "view",
  "shortenNumbers",
  "hasGivenUp",
  "close",
];

const WRITTEN_AT = new Date(2027, 0, 1, 22, 41);

/** A workbook whose engine can be stopped, and what it has told about that. */
async function openStoppable({ failures = 0 } = {}) {
  const sheets = SHEETS.map((sheet) => ({ ...sheet, id: "data" }));
  const engines: Engine[] = [];
  const open = async (): Promise<Engine> => {
    if (engines.length > 0 && failures > 0) {
      failures -= 1;
      throw new RangeError("There is no memory for an engine.");
    }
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

it("isn't opened for ever when each engine works for long before it stops", async () => {
  using _reported = spyOn(globalThis, "reportError").mockImplementation(() => undefined);
  let now = 0;
  using _clock = spyOn(performance, "now").mockImplementation(() => now);
  const { workbook, engines, told, stop } = await openStoppable();
  const askSlowly = (): void => {
    using _question = spyOn(engines.at(-1)!, "currentRegion").mockImplementation(() => {
      now += 5_000;
      stop();
      return engines.at(-1)!.store.currentRegion(0, 0, 0);
    });
    workbook.currentRegion("data", 0, 0);
  };
  workbook.subscribe((reopened) => reopened?.writtenAt && askSlowly());
  askSlowly();
  for (let turn = 0; turn < 20; turn += 1) await workbook.edit([]);
  expect(engines.length).toBeLessThan(6);
  expect(told.at(-1)!.writtenAt).toBeNull();
  await workbook.close();
});

it("counts one stop once when the engine stops while an edit is being planned", async () => {
  using reported = spyOn(globalThis, "reportError").mockImplementation(() => undefined);
  const { workbook, told, stop } = await openStoppable();
  const areSame = () => {
    stop();
    return workbook.currentRegion("data", 0, 0).length === 0;
  };
  const planned = workbook.editChosen({ chosenAt: workbook.moment, areSame }, () => write("A1"));
  expect((await planned).status).toBe("refused");
  expect((await workbook.edit(write("A1"))).status).toBe("changed");
  expect(reported).toHaveBeenCalledTimes(1);
  expect(told).toHaveLength(1);
  await workbook.close();
});

it("tries again when a new engine can't be opened", async () => {
  using reported = spyOn(globalThis, "reportError").mockImplementation(() => undefined);
  const { workbook, told, stop } = await openStoppable({ failures: 2 });
  await workbook.edit(write("A1"));
  stop();
  expect(workbook.currentRegion("data", 0, 0)).toHaveLength(0);
  expect((await workbook.edit(write("A2"))).status).toBe("changed");
  expect(told).toEqual([{ writtenAt: WRITTEN_AT, missingCount: 1 }]);
  expect(reported).toHaveBeenCalledTimes(3);
  await workbook.close();
});

it("says that it can't go on when no new engine can be opened, and can still be closed", async () => {
  using _reported = spyOn(globalThis, "reportError").mockImplementation(() => undefined);
  const { workbook, told, stop } = await openStoppable({ failures: Infinity });
  stop();
  const answers = [await workbook.edit(write("A1")), await workbook.edit(write("A1"))];
  expect(answers.map(({ status }) => status)).toEqual(["refused", "refused"]);
  expect(told).toEqual([{ writtenAt: null, missingCount: 0 }]);
  await workbook.close();
});

it("can be closed when the engine stops in it, and twice, and refuses edits afterwards", async () => {
  using reported = spyOn(globalThis, "reportError").mockImplementation(() => undefined);
  const { workbook, stop } = await openStoppable();
  stop();
  await workbook.close();
  await workbook.close();
  expect(reported).toHaveBeenCalledTimes(1);
  expect((await workbook.edit(write("A1"))).status).toBe("refused");
});

it("doesn't trust the kept places after an undo whose step Rust has dropped", async () => {
  const { workbook, engines } = await openStoppable();
  await workbook.edit([{ action: "insertCells", target: "Data!2:2" }]);
  await workbook.edit(write("A5"));
  const chosenAt = workbook.moment;
  // As Rust answers when somebody else has written all cells of the step since.
  const [engine] = engines;
  using undo = spyOn(engine!, "undo");
  undo.mockImplementationOnce(() => {
    const dropped = JSON.parse(engine!.store.undo("{}"));
    return { ...dropped, status: "unchanged", version: chosenAt.version };
  });
  await workbook.undo();
  expect((await workbook.undo()).status).toBe("changed");
  expect(workbook.keepsPlacesSince(chosenAt)).toBe(false);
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
