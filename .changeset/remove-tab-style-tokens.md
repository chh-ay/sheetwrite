---
"@sheetwrite/core": minor
---

**Breaking:** the sheet tab variables deprecated in 0.7.2, `--sheetwrite-tab-font`, `--sheetwrite-tab-hover-bg` and `--sheetwrite-tab-active-bg`, are removed and no longer do anything. With none of them set, the tabs look as before.

Migration: set the general widget tokens on the tab bar instead: `--sheetwrite-widget-font`, `--sheetwrite-menu-hover` and `--sheetwrite-widget-selection` on `.sheetwrite-tabbar` (`.sheetwrite-shell-bottom-row` in the spreadsheet shell). See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/).
