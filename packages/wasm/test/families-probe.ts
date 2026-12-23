// Loads engine families on demand, in a process of its own: the Node loader preloads every
// family unless `SHEETWRITE_ENGINE_FAMILIES` names others before the package loads.
import { CellStore, FAMILY_BITS, families, load } from "../loader-node.mjs";

await load();
// Every formula needs it, and only a formula that was read asks for the family of its function.
await families.load(["calculation"]);
const store = new CellStore();
const sheet = store.addSheet(1, 1);
const read = (): string | number | undefined => {
  const cell = store.getCell(sheet, 0, 0);
  const value = cell.string ?? cell.num;
  cell.free();
  return value;
};

store.setFormula(sheet, 0, 0, "=NORM.DIST(1,0,1,TRUE)", 0);
store.recompute(sheet);
const before = read();
const statsBefore = families.isResident("stats");

const stop = families.onResident((mask) => store.recalculateFamilies(mask));
const arrived = await families.loadPending();
stop();
const after = read();

let calls = 0;
const listen = (): void => {
  const stop_listening = families.onResident(() => {
    calls += 1;
    stop_listening();
    if (calls < 100) listen();
  });
};
listen();
await families.load(["math"]);
const calls_per_arrival = calls;
const array = await families.load(["array"]);

console.log(
  JSON.stringify({
    before,
    statsBefore,
    arrivedStatsOnly: arrived === 1 << FAMILY_BITS.stats,
    after,
    // The array family requires LAMBDA, so both arrive together.
    arrayWithLambda: array === ((1 << FAMILY_BITS.array) | (1 << FAMILY_BITS.lambda)),
    // A listener that listens again waits for the next arrival.
    callsPerArrival: calls_per_arrival,
  }),
);
