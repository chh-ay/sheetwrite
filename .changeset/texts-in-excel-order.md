---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": minor
---

Texts sort and compare in the order Excel puts them, in every script: the sheet's sort, `SORT`, `<`, `>`, sorted lookups, and the lists of filters, slicers and pivots.

- Accents decide only between texts with the same letters, so `Ärger` stands between `Arger` and `azur`, not after `zebra`.
- Hyphens and apostrophes decide last, also in formulas.
- `=`, `XLOOKUP`, `XMATCH`, `COUNTIF`, `SUMIFS`, `UNIQUE`, `GROUPBY`, `SWITCH` and the database functions call two texts equal when Excel does: `straße` and `strasse`, or `é` written as one character or as two.

**Upgrade:** sorted results change for texts with accents, signs, hyphens or letters outside English. `UNIQUE`, `GROUPBY` and `COUNTIF` can count texts together that they kept apart before. To keep such texts apart, compare them with `EXACT`.
