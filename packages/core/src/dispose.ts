/**
 * `Symbol.dispose` as a constant, for classes bundlers must still drop when
 * they are unused. Webpack takes a computed `[Symbol.dispose]` key for a side
 * effect, so it keeps such a class, with all it imports, in an app that never
 * creates one; a `[DISPOSE]` key it can drop. Reading `Symbol.dispose` here is
 * itself a side effect to webpack, which keeps this module whole, so it holds
 * nothing else.
 *
 * A public class declares `[Symbol.dispose](): void;` as the signature and
 * implements it as `[DISPOSE]() {}`: both name the same symbol, the
 * declarations and hovers show the signature, and the emitted code has only
 * the implementation.
 */
export const DISPOSE: typeof Symbol.dispose = Symbol.dispose;
