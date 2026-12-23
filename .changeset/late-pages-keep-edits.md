---
"@sheetwrite/core": patch
---

On a sheet with a data source, rows that arrive late no longer undo newer edits:

- Formats, cleared formats and cut cells stay when an answer arrives that was asked for before them. Values already did.
- When someone else types into a cell that this grid hasn't loaded yet, the cell also gets its format as soon as its rows arrive. It stayed without one before.
