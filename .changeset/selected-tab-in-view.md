---
"@sheetwrite/core": patch
---

The selected sheet tab shows whole between the strip's scroll arrows once the page has settled, as in Excel. On a phone the strip scrolled the tab into view only when it first drew, before the page's width and fonts had settled, so a tab such as "Summary" could stay half under the trailing arrow. Now the strip shows the active tab whole again whenever the strip or the tab changes size.
