---
"@sheetwrite/core": minor
---

Version history checks archived commits by the same ID rule as new ones: a mutation, author or restored version ID of at most 256 UTF-8 bytes. An archive written before 0.7.0 that holds a longer ID, such as 129 "é", now fails to replay with an `integrity` `HistoryError`. Document IDs keep their bound of 256 UTF-16 code units.
