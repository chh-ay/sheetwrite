/**
 * The rules Excel holds a worksheet's column definitions (`<cols>`) to when it
 * opens a package: each `<col>` spans columns 1 to 16,384 from `min` to `max`,
 * the spans ascend without overlapping, and a `style` points into `cellXfs`.
 * Each problem names the part and the rule.
 */

import { createCodecContext } from "../src/resources.js";
import { parseXml, type XmlElement, xmlAttribute, xmlChild, xmlChildren } from "../src/xml.js";

const CONTEXT = createCodecContext("import");

/** Excel's last column, XFD. */
const MAX_COLUMN = 16_384;

type Files = Readonly<Record<string, Uint8Array>>;

function part_xml(files: Files, name: string): XmlElement | undefined {
  const bytes = files[name];
  return bytes === undefined ? undefined : parseXml(bytes, name, CONTEXT);
}

/** The number of cell formats `xl/styles.xml` defines, which a `style` index must stay under. */
function cell_format_count(files: Files): number {
  const styles = part_xml(files, "xl/styles.xml");
  const cell_xfs = styles ? xmlChild(styles, "cellXfs") : undefined;
  return cell_xfs ? xmlChildren(cell_xfs, "xf").length : 0;
}

/** Problems with the `<col>` definitions of every worksheet in `files`. */
export function columnProblems(files: Files): string[] {
  const problems: string[] = [];
  const formats = cell_format_count(files);
  for (const name of Object.keys(files)) {
    if (!/^xl\/worksheets\/[^/]+\.xml$/u.test(name)) continue;
    const root = part_xml(files, name);
    const cols = root ? xmlChild(root, "cols") : undefined;
    if (!cols) continue;
    let previous = 0;
    for (const col of xmlChildren(cols, "col")) {
      const min = Number(xmlAttribute(col, "min"));
      const max = Number(xmlAttribute(col, "max"));
      if (!Number.isInteger(min) || !Number.isInteger(max) || min < 1 || max > MAX_COLUMN) {
        problems.push(`${name}: col ${min}:${max} lies outside columns 1 to ${MAX_COLUMN}`);
      } else if (min > max) {
        problems.push(`${name}: col ${min}:${max} ends before it starts`);
      } else if (min <= previous) {
        problems.push(`${name}: col ${min}:${max} overlaps or precedes the col before it`);
      }
      previous = Math.max(previous, max);
      const style = xmlAttribute(col, "style");
      if (style !== undefined && !(Number.isInteger(Number(style)) && Number(style) < formats)) {
        problems.push(`${name}: col ${min}:${max} style ${style} is past cellXfs`);
      }
    }
  }
  return problems;
}
