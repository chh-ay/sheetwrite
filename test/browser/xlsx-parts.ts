import { readFile } from "node:fs/promises";
import { inflateRawSync } from "node:zlib";

import { expect, type Page } from "@playwright/test";

const ZIP_END_SIGNATURE = 0x06054b50;
const ZIP_CENTRAL_SIGNATURE = 0x02014b50;
const ZIP_END_MIN_SIZE = 22;
/** Offsets inside the end record and a central directory entry (APPNOTE 4.3.12, 4.3.16). */
const END_ENTRY_COUNT = 10;
const END_DIRECTORY_OFFSET = 16;
const CENTRAL_METHOD = 10;
const CENTRAL_COMPRESSED_SIZE = 20;
const CENTRAL_NAME_LENGTH = 28;
const CENTRAL_EXTRA_LENGTH = 30;
const CENTRAL_COMMENT_LENGTH = 32;
const CENTRAL_LOCAL_OFFSET = 42;
const CENTRAL_HEADER_SIZE = 46;
const LOCAL_NAME_LENGTH = 26;
const LOCAL_EXTRA_LENGTH = 28;
const LOCAL_HEADER_SIZE = 30;
const METHOD_STORED = 0;

/** Every part of an .xlsx package, by its name, as text. */
function xlsx_parts(bytes: Buffer): Map<string, string> {
  let end = bytes.length - ZIP_END_MIN_SIZE;
  while (end >= 0 && bytes.readUInt32LE(end) !== ZIP_END_SIGNATURE) end--;
  if (end < 0) throw new Error("The download is not a ZIP package");

  const parts = new Map<string, string>();
  const entry_count = bytes.readUInt16LE(end + END_ENTRY_COUNT);
  let entry = bytes.readUInt32LE(end + END_DIRECTORY_OFFSET);
  for (let index = 0; index < entry_count; index++) {
    if (bytes.readUInt32LE(entry) !== ZIP_CENTRAL_SIGNATURE) {
      throw new Error(`The ZIP directory is broken at byte ${entry}`);
    }
    const name_length = bytes.readUInt16LE(entry + CENTRAL_NAME_LENGTH);
    const name = bytes.toString(
      "utf8",
      entry + CENTRAL_HEADER_SIZE,
      entry + CENTRAL_HEADER_SIZE + name_length,
    );
    const local = bytes.readUInt32LE(entry + CENTRAL_LOCAL_OFFSET);
    const data_start =
      local +
      LOCAL_HEADER_SIZE +
      bytes.readUInt16LE(local + LOCAL_NAME_LENGTH) +
      bytes.readUInt16LE(local + LOCAL_EXTRA_LENGTH);
    const data = bytes.subarray(
      data_start,
      data_start + bytes.readUInt32LE(entry + CENTRAL_COMPRESSED_SIZE),
    );
    const stored = bytes.readUInt16LE(entry + CENTRAL_METHOD) === METHOD_STORED;
    parts.set(name, (stored ? data : inflateRawSync(data)).toString("utf8"));
    entry +=
      CENTRAL_HEADER_SIZE +
      name_length +
      bytes.readUInt16LE(entry + CENTRAL_EXTRA_LENGTH) +
      bytes.readUInt16LE(entry + CENTRAL_COMMENT_LENGTH);
  }
  return parts;
}

/**
 * Presses the showcase's Download .xlsx button and returns the parts of the
 * file it downloads, after checking its name and the sentence under it.
 */
export async function downloadShowcaseXlsx(
  page: Page,
  filename: string,
): Promise<Map<string, string>> {
  // A page of tabs has a download section in each; only the open tab's shows.
  const button = page.getByTestId("excel-download").filter({ visible: true });
  // The section hydrates when it comes into view, as a reader scrolls to it.
  await button.scrollIntoViewIfNeeded();
  await expect(button).toBeEnabled({ timeout: 30_000 });
  await expect(page.getByTestId("excel-download-opens").filter({ visible: true })).toContainText(
    "is pending",
  );

  const [download] = await Promise.all([page.waitForEvent("download"), button.click()]);
  expect(download.suggestedFilename()).toBe(filename);
  await expect(page.getByTestId("excel-download-result").filter({ visible: true })).toContainText(
    "bytes",
  );
  return xlsx_parts(await readFile(await download.path()));
}
