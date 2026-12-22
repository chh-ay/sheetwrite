---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

- **Part of a spill can be cut, inserted or deleted**, as in Excel: its cells move as empty ones and the spill stays. Before, the edit was refused. Undo of a cut into a spill works for the same reason.
- **Hiding many rows is fast:** 5,000 rows on a sheet of 200,000 took 4.5 s, and undoing their deletion as long; both now take under 0.1 s.
- **A table row that is moved to the table's last place** can be undone. Before, undo was refused.
