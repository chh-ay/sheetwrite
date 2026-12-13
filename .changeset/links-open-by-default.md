---
"@sheetwrite/core": minor
---

**Breaking:** following a link now does what Excel does. Ctrl+click (Cmd+click on macOS), a tap on a link on touch, the cell menu's **Open Hyperlink** and `grid.activateHyperlink()` open an `https:` or `mailto:` link in a new tab with `noopener,noreferrer`, and go to a link into the workbook, selecting its cells. The new default `hyperlinkActivation` is `"open"`; `"event-only"`, `"internal-navigation"` and `"disabled"` stay. `hyperlink-activate` still fires first, with the target validated again, and its new `preventDefault()` keeps the grid from following the link. On macOS, Ctrl+click no longer follows a link, because it opens the cell menu.

Migration: a host that opened links from its `hyperlink-activate` listener calls `event.preventDefault()` there, or sets `hyperlinkActivation: "event-only"` to keep the 0.7 behavior. See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/).
