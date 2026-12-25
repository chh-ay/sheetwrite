/**
 * Inline code shorter than this fits a phone line, so it never needs to break
 * at a hyphen or quote; longer code keeps wrapping to avoid sideways scroll.
 */
export const SHORT_CODE_LENGTH = 32;

/** The class that keeps short inline code on one line. */
export const SHORT_CODE_CLASS = "sw-code-token";

/**
 * The places where a name in code may break over lines: between the words of
 * a camelCase or PascalCase name (`Storage|Error`, `XML|Http`), and after a
 * dot, slash, underscore, hyphen, opening parenthesis, comma or bar that a
 * name follows. A formula also breaks after the comma or semicolon before a
 * number (`PV(0.05,|12`). Never inside a word or a number (`1,000`).
 */
const CODE_WORD_BREAK =
  /(?<=[a-z0-9])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z])|(?<=[./_(,|-])(?=[A-Za-z$"'[{])|(?<=;)(?=\S)|(?<=,)(?=[-\d])(?!\d{3}(?!\d))/;

/** `text` cut at the places where a name in code may break; the parts join back to `text`. */
export function codeWords(text: string): string[] {
  return text.split(CODE_WORD_BREAK);
}

/** A run of a caption: prose, or inline code. */
export interface CaptionPart {
  readonly text: string;
  readonly isCode: boolean;
}

/**
 * A caption string cut into prose and inline code. As in Markdown, text
 * between two backticks is code. Captions are component props and figure
 * data, so they never pass through the Markdown pipeline; their renderers
 * call this instead. An unpaired backtick fails the build.
 */
export function captionParts(caption: string): CaptionPart[] {
  const runs = caption.split("`");
  if (runs.length % 2 === 0) throw new Error(`The caption "${caption}" has an unpaired backtick`);
  return runs.flatMap((text, index) => (text === "" ? [] : [{ text, isCode: index % 2 === 1 }]));
}
