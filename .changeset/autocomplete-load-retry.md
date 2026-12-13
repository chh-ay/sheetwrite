---
"@sheetwrite/core": patch
---

When the code for AutoComplete and Pick From Drop-down List fails to load, for example offline or across a deploy, the next edit loads it again. Before, one failed load turned both off until the page reloaded.
