---
"@sheetwrite/core": patch
---

The Conditional Formatting Rules Manager's list is a list surface like the dialogs' other lists: a rounded frame with padding, a smaller muted header over a divider, a hairline between rules and the selection tint on the selected rule. On a phone each rule is a two-line item: its name, ending in an ellipsis when long, beside its format sample, then "Applies to" and the reference, underlined as editable, with Stop If True as a labelled check whose label is the whole target.

A focused field (a dialog's text box or list, a ribbon box, the name box, the formula bar) recolours its own frame: the border turns to the focus colour with a hairline against it, one 2 px band, instead of a ring outside a grey border. In the small conditional-format dialogs, "with" is at body size on the fields' baseline and wraps together with the format list.
