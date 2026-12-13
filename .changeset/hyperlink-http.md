---
"@sheetwrite/core": minor
"@sheetwrite/xlsx": minor
---

Plain `http://` links are kept, as Excel keeps them. `isSafeExternalHyperlink` admits an absolute `http:` URL under the rules of `https:`: a host, no user name or password, no control characters, at most 2,048 characters. XLSX import keeps an Excel file's `http://` links instead of dropping them with a `hyperlink` warning, and export writes them back. `setHyperlink`, synced operations, pasted links and the ribbon's **Link** form accept them, and following one opens it in a new tab with `noopener,noreferrer`, as an `https:` link does. Every other scheme, such as `javascript:`, `vbscript:`, `data:` and `file:`, is still refused.
