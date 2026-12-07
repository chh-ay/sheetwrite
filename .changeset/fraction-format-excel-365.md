---
"@sheetwrite/wasm": patch
"@sheetwrite/core": patch
---

Fraction formats show what Microsoft 365 Excel shows, in TEXT and in cells:

- A negative number that rounds to zero keeps its sign when the code shows a whole number: `-0.0001` as `# ?/?` is `-0    `, not `0    `.
- When the fraction rounds away with a fixed denominator, the blanks are as wide as the denominator: `2` as `# ?/2` is `2` and four spaces, and as `# ??/100` it is `2` and seven spaces.

TEXT with a percent code that takes the number past the largest number, such as `=TEXT(9.99999999999999E+307,"0%")`, returns `#VALUE!`, as Excel does, instead of `#NUM!`.
