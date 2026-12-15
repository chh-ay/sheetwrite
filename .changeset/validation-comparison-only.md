---
"@sheetwrite/core": minor
"@sheetwrite/xlsx": minor
---

Number, date, time and text-length validation conditions no longer take `min` and `max`; their bounds are a `comparison` only. Write `{ kind: "number", min: 1, max: 10 }` as `{ kind: "number", comparison: { operator: "between", min: 1, max: 10 } }`, a lone `min` as `comparison: { operator: "greaterThanOrEqual", value: min }` and a lone `max` as `comparison: { operator: "lessThanOrEqual", value: max }`. TypeScript points at each one, and a document or operation that still has `min` or `max` fails validation with `invalid-value` at `condition.min` or `condition.max`. A condition without a `comparison` takes any value of its kind. XLSX import now gives every rule its `comparison` with Excel's operator, so a rule Excel stores as "between" or "equal to" reads back as that operator.
