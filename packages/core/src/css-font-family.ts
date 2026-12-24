/** A font name as CSS text. A file can bring any name, also one with quotes or commas. */
export function cssFontFamily(name: string): string {
  return `"${name.replace(/["\\]/gu, "\\$&")}"`;
}

const FIRST_FAMILY =
  /^\s*(?:"(?<double>(?:[^"\\]|\\.)*)"|'(?<single>(?:[^'\\]|\\.)*)'|(?<plain>[^,]*))/su;
const ESCAPE = /\\(?:(?<hex>[0-9a-f]{1,6})\s?|(?<character>.))/gisu;
const HEX_RADIX = 16;
const LAST_CODE_POINT = 0x10_ffff;

/** The first name of a CSS `font-family` list, without its quotes and escapes. */
export function firstFontFamily(list: string): string {
  const { double, single, plain = "" } = FIRST_FAMILY.exec(list)?.groups ?? {};
  return (double ?? single ?? plain.trim()).replace(ESCAPE, (_, hex, character) => {
    if (hex === undefined) return character;

    const code = Number.parseInt(hex, HEX_RADIX);
    return code <= LAST_CODE_POINT ? String.fromCodePoint(code) : "\ufffd";
  });
}
