---
"@sheetwrite/core": patch
---

Conditional Formatting's rule dialogs preview their rule on the sheet while they are open, as Excel does: Highlight Cells Rules and Top/Bottom Rules (Greater Than…, Top 10 Items…) and New Formatting Rule and Edit Formatting Rule show the rule as it stands over its cells on each edit, first in priority. The preview is no document change: Cancel takes it away, and OK adds the rule as one undo step.
