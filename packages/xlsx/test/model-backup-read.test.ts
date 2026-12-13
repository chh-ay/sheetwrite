import { expect, it } from "bun:test";

import { decompressPlainLz77, readBackupFile } from "../src/model/backup-read.js";
import { writeModelBackup } from "../src/model/container.js";

const bytes = (hex: string) => Uint8Array.from(hex.split(" "), (pair) => Number.parseInt(pair, 16));
const text = (value: Uint8Array) => new TextDecoder().decode(value);

it("decompresses plain LZ77 as [MS-XCA] 3.1's examples do", () => {
  const alphabet = "abcdefghijklmnopqrstuvwxyz";
  const literals = bytes(
    `3f 00 00 00 ${[...alphabet].map((letter) => letter.charCodeAt(0).toString(16)).join(" ")}`,
  );
  expect(text(decompressPlainLz77(literals, alphabet.length))).toBe(alphabet);
  // "abc" then one match 297 bytes long, 3 back, its length in a nibble, a byte and two bytes.
  const repeated = bytes("ff ff ff 1f 61 62 63 17 00 0f ff 26 01");
  expect(text(decompressPlainLz77(repeated, 300))).toBe("abc".repeat(100));
  // A match before the start of the output is not followed.
  expect(() => decompressPlainLz77(bytes("ff ff ff ff 17 00"), 10)).toThrow();
});

it("reads a file of the backup by its path, and nothing from a part it cannot follow", () => {
  const content = new TextEncoder().encode("x".repeat(5000));
  const part = writeModelBackup({
    databaseId: "4D1B1E83-0D43-4F41-8C3B-0E3F1A2B3C4D",
    partitions: [],
    groups: [
      {
        objectClass: 8,
        id: "MdxScript",
        name: "MdxScript",
        objectVersion: 0,
        folder: "db.0.db\\Model.0.cub",
        objectId: "9C0D1E2F-3A4B-4C5D-8E6F-7A8B9C0D1E2F",
        files: [{ path: "db.0.db\\Model.0.cub\\MdxScript.0.scr.xml", content }],
      },
    ],
  });
  const wanted = (path: string) => path.endsWith("\\MdxScript.0.scr.xml");
  expect(readBackupFile(part, wanted, 1 << 20)).toEqual(content);
  expect(readBackupFile(part, () => false, 1 << 20)).toBeUndefined();
  expect(readBackupFile(part, wanted, 100)).toBeUndefined();
  expect(readBackupFile(part.subarray(0, 4096), wanted, 1 << 20)).toBeUndefined();
});
