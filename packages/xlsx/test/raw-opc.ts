import { strFromU8, strToU8, unzipSync, zipSync } from "fflate";

import { PACKAGE_RULES } from "./package-rules.js";

export const FIXED_ZIP_TIME = new Date(1980, 0, 1);
export const PACKAGE_REL = "http://schemas.openxmlformats.org/package/2006/relationships";
export const TRANSITIONAL_MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const STRICT_MAIN = "http://purl.oclc.org/ooxml/spreadsheetml/main";
export const TRANSITIONAL_REL =
  "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const STRICT_REL = "http://purl.oclc.org/ooxml/officeDocument/relationships";
const MACRO_WORKBOOK = "application/vnd.ms-excel.sheet.macroEnabled.main+xml";

/** `xl/metadata.xml` of `dynamic_array02.xlsx`, a file Excel 365 saved (XlsxWriter's comparison corpus). */
export const EXCEL_METADATA =
  '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<metadata xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:xda="http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray"><metadataTypes count="1"><metadataType name="XLDAPR" minSupportedVersion="120000" copy="1" pasteAll="1" pasteValues="1" merge="1" splitFirst="1" rowColShift="1" clearFormats="1" clearComments="1" assign="1" coerce="1" cellMeta="1"/></metadataTypes><futureMetadata name="XLDAPR" count="1"><bk><extLst><ext uri="{bdbb8cdc-fa1e-496e-a857-3c3f30c029c3}"><xda:dynamicArrayProperties fDynamic="1" fCollapsed="0"/></ext></extLst></bk></futureMetadata><cellMetadata count="1"><bk><rc t="1" v="0"/></bk></cellMetadata></metadata>';

/** The `rawXlsx` parts that give a one-sheet file Excel's dynamic-array metadata, which its `cm="1"` cells point at. */
export const EXCEL_METADATA_PARTS = {
  workbookRelationships: `<Relationship Id="rId2" Type="${TRANSITIONAL_REL}/sheetMetadata" Target="metadata.xml"/>`,
  extraFiles: { "xl/metadata.xml": EXCEL_METADATA },
  extraOverrides: [
    '<Override PartName="/xl/metadata.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml"/>',
  ],
} satisfies Partial<RawXlsxOptions>;

function resolve_target(source: string, target: string): string {
  if (target.startsWith("/")) return target.slice(1);
  const segments = source.split("/").slice(0, -1);
  for (const segment of target.split("/")) {
    if (segment === "..") segments.pop();
    else if (segment !== ".") segments.push(segment);
  }
  return segments.join("/");
}

/**
 * Structural checks Excel applies before it offers to repair a file: every
 * part has a content type, every internal relationship target exists, every
 * `r:` reference resolves, a macro workbook keeps its macro content type, and
 * the package keeps the rule sets of `package-rules.ts`.
 */
export function packageProblems(bytes: Uint8Array): string[] {
  const files = unzipSync(bytes);
  const problems: string[] = [];
  const content_types = strFromU8(files["[Content_Types].xml"] ?? new Uint8Array());
  const defaults = new Set(
    [...content_types.matchAll(/<Default Extension="([^"]+)"/g)].map((match) =>
      match[1]?.toLowerCase(),
    ),
  );
  const overrides = new Map(
    [...content_types.matchAll(/<Override PartName="\/([^"]+)" ContentType="([^"]+)"/g)].map(
      (match) => [match[1], match[2]],
    ),
  );
  for (const part of overrides.keys())
    if (part && !files[part]) problems.push(`override for missing ${part}`);
  for (const part of Object.keys(files)) {
    if (part === "[Content_Types].xml" || part.endsWith("/")) continue;
    const extension = part.slice(part.lastIndexOf(".") + 1).toLowerCase();
    if (!overrides.has(part) && !defaults.has(extension))
      problems.push(`${part} has no content type`);
  }
  const relationships = new Map<string, Set<string>>();
  for (const [part, data] of Object.entries(files)) {
    const match = /^(.*\/)?_rels\/([^/]+)\.rels$/.exec(part);
    if (!match) continue;
    const source = `${match[1] ?? ""}${match[2] ?? ""}`;
    const ids = new Set<string>();
    for (const relationship of strFromU8(data).matchAll(/<Relationship ([^>]+)\/>/g)) {
      const attributes = relationship[1] ?? "";
      const id = /Id="([^"]+)"/.exec(attributes)?.[1] ?? "";
      if (ids.has(id)) problems.push(`duplicate ${id} in ${part}`);
      ids.add(id);
      if (attributes.includes('TargetMode="External"')) continue;
      const target = resolve_target(source, /Target="([^"]+)"/.exec(attributes)?.[1] ?? "");
      if (!files[target]) problems.push(`${part} ${id} points at missing ${target}`);
    }
    relationships.set(source, ids);
  }
  if (!files["_rels/.rels"] || !strFromU8(files["_rels/.rels"]).includes("/officeDocument")) {
    problems.push("no office document relationship");
  }
  for (const [part, data] of Object.entries(files)) {
    if (!part.endsWith(".xml")) continue;
    for (const reference of strFromU8(data).matchAll(/\br:(?:id|embed|link|pict)="([^"]*)"/g)) {
      if (!relationships.get(part)?.has(reference[1] ?? ""))
        problems.push(`${part} references unknown ${reference[1]}`);
    }
  }
  if (
    Boolean(files["xl/vbaProject.bin"]) !==
    (overrides.get("xl/workbook.xml") === MACRO_WORKBOOK)
  ) {
    problems.push("workbook content type does not match its macro project");
  }
  return [...problems, ...PACKAGE_RULES.flatMap((rule) => rule(files))];
}

interface RawSheet {
  name?: string;
  xml: string;
  state?: "visible" | "hidden" | "veryHidden";
  relationships?: string;
}

export interface RawXlsxOptions {
  strict?: boolean;
  sheets: readonly RawSheet[];
  workbookPr?: string;
  workbookExtra?: string;
  workbookRelationships?: string;
  rootRelationships?: string;
  styles?: string;
  sharedStrings?: string;
  theme?: string;
  extraFiles?: Readonly<Record<string, string | Uint8Array>>;
  extraOverrides?: readonly string[];
  compressionLevel?: 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9;
}

export function rawZip(
  files: Readonly<Record<string, string | Uint8Array>>,
  level: RawXlsxOptions["compressionLevel"] = 6,
): Uint8Array {
  return zipSync(
    Object.fromEntries(
      Object.entries(files).map(([name, value]) => [
        name,
        typeof value === "string" ? strToU8(value) : value,
      ]),
    ),
    { level, mtime: FIXED_ZIP_TIME },
  );
}

export function worksheet(body: string, strict = false): string {
  return `<?xml version="1.0"?><worksheet xmlns="${strict ? STRICT_MAIN : TRANSITIONAL_MAIN}" xmlns:r="${strict ? STRICT_REL : TRANSITIONAL_REL}">${body}</worksheet>`;
}

export function rawXlsx(options: RawXlsxOptions): Uint8Array {
  const strict = options.strict ?? false;
  const main = strict ? STRICT_MAIN : TRANSITIONAL_MAIN;
  const rel = strict ? STRICT_REL : TRANSITIONAL_REL;
  const sheets = options.sheets.length > 0 ? options.sheets : [{ xml: worksheet("<sheetData/>") }];
  const overrides = [
    '<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>',
    ...sheets.map(
      (_, index) =>
        `<Override PartName="/xl/worksheets/sheet${index + 1}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>`,
    ),
    ...(options.styles
      ? [
          '<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>',
        ]
      : []),
    ...(options.sharedStrings
      ? [
          '<Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>',
        ]
      : []),
    ...(options.theme
      ? [
          '<Override PartName="/xl/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>',
        ]
      : []),
    ...(options.extraOverrides ?? []),
  ];
  let next_relationship = sheets.length + 1;
  const workbook_relationships = [
    ...sheets.map(
      (_, index) =>
        `<Relationship Id="rId${index + 1}" Type="${rel}/worksheet" Target="worksheets/sheet${index + 1}.xml"/>`,
    ),
    ...(options.styles
      ? [`<Relationship Id="rId${next_relationship++}" Type="${rel}/styles" Target="styles.xml"/>`]
      : []),
    ...(options.sharedStrings
      ? [
          `<Relationship Id="rId${next_relationship++}" Type="${rel}/sharedStrings" Target="sharedStrings.xml"/>`,
        ]
      : []),
    ...(options.theme
      ? [
          `<Relationship Id="rId${next_relationship++}" Type="${rel}/theme" Target="theme/theme1.xml"/>`,
        ]
      : []),
    options.workbookRelationships ?? "",
  ].join("");
  const files: Record<string, string | Uint8Array> = {
    "[Content_Types].xml": `<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>${overrides.join("")}</Types>`,
    "_rels/.rels": `<?xml version="1.0"?><Relationships xmlns="${PACKAGE_REL}"><Relationship Id="rId1" Type="${rel}/officeDocument" Target="xl/workbook.xml"/>${options.rootRelationships ?? ""}</Relationships>`,
    "xl/workbook.xml": `<?xml version="1.0"?><workbook xmlns="${main}" xmlns:r="${rel}">${options.workbookPr ?? ""}<sheets>${sheets
      .map(
        (sheet, index) =>
          `<sheet name="${sheet.name ?? `Raw${index + 1}`}" sheetId="${index + 1}"${sheet.state && sheet.state !== "visible" ? ` state="${sheet.state}"` : ""} r:id="rId${index + 1}"/>`,
      )
      .join("")}</sheets>${options.workbookExtra ?? ""}</workbook>`,
    "xl/_rels/workbook.xml.rels": `<?xml version="1.0"?><Relationships xmlns="${PACKAGE_REL}">${workbook_relationships}</Relationships>`,
    ...Object.fromEntries(
      sheets.flatMap((sheet, index) => {
        const number = index + 1;
        return [
          [`xl/worksheets/sheet${number}.xml`, sheet.xml],
          ...(sheet.relationships
            ? [
                [
                  `xl/worksheets/_rels/sheet${number}.xml.rels`,
                  `<?xml version="1.0"?><Relationships xmlns="${PACKAGE_REL}">${sheet.relationships}</Relationships>`,
                ],
              ]
            : []),
        ] as [string, string][];
      }),
    ),
    ...(options.styles ? { "xl/styles.xml": options.styles } : {}),
    ...(options.sharedStrings ? { "xl/sharedStrings.xml": options.sharedStrings } : {}),
    ...(options.theme ? { "xl/theme/theme1.xml": options.theme } : {}),
    ...(options.extraFiles ?? {}),
  };
  return rawZip(files, options.compressionLevel);
}

export function stylesXml(body: string, strict = false): string {
  return `<?xml version="1.0"?><styleSheet xmlns="${strict ? STRICT_MAIN : TRANSITIONAL_MAIN}">${body}</styleSheet>`;
}

export const BASE_STYLES_BODY =
  '<fonts count="1"><font/></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellXfs>';
