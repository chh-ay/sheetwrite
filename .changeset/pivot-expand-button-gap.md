---
"@sheetwrite/core": patch
---

A pivot item's +/- button is drawn as Excel draws it. It sits a clear gap (0.3 em) before its label, is centred on the label's digits, and is about 1.1 times their height, never under 9 px at 100 %. It scales with the font and the zoom and lands on device pixels. Its lines, in the label's colour, are one pixel at 100 % and thicken with the zoom, so they stay crisp. A finger hits it anywhere in the row before the label; a mouse hits the box and a small margin. Labels without a button keep their place.
