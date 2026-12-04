---
"@sheetwrite/core": minor
"@sheetwrite/xlsx": patch
"@sheetwrite/queries": patch
---

Every error Sheetwrite writes has a stable `messageId`, such as `"addon-listed-twice"`, beside its `code`, and `toJSON()` includes it. The new errors reference in the docs lists every id with its English text. The English texts load under the `development` export condition and in Node and Bun; a production browser build leaves them out, so its first load is smaller, and an error's `message` there reads `Sheetwrite error <id> <parameters>: <link>`. `errorMessagesAddon()` from `@sheetwrite/core/error-messages` installs the English texts in production.

**Migration:** branch on `error.code` as before. Code that shows or matches `error.message` in a production browser build should use `code` or install `errorMessagesAddon()`. `SheetwriteError` and its subclasses still accept a text message from a host.
