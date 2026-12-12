import { expect, it } from "bun:test";

import {
  cryptKeyBytes,
  decryptDataSourceText,
  encryptDataSourceText,
  tripleDesCbc,
} from "../src/model/data-source-cipher.js";

const hex = (text: string): Uint8Array =>
  Uint8Array.from(text.match(/../gu) ?? [], (pair) => Number.parseInt(pair, 16));
const to_hex = (bytes: Uint8Array): string =>
  [...bytes].map((byte) => byte.toString(16).padStart(2, "0")).join("");

it("encrypts and decrypts NIST SP 800-67's Triple DES example", () => {
  // SP 800-67 Rev. 1, appendix B: three keys, "The qufck brown fox jump" in three ECB blocks.
  const key = hex("0123456789abcdef23456789abcdef01456789abcdef0123");
  const plain = new TextEncoder().encode("The qufck brown fox jump");
  const zero = new Uint8Array(8);
  // With a zero IV, CBC over one block is ECB.
  const blocks = [0, 8, 16].map((at) =>
    to_hex(tripleDesCbc(plain.subarray(at, at + 8), key, zero, true)),
  );
  expect(blocks.join("")).toBe("a826fd8ce53b855fcce21c8112256fe668d5c05dd9b6b900");
  const cipher = tripleDesCbc(plain, key, zero, true);
  expect(new TextDecoder().decode(tripleDesCbc(cipher, key, zero, false))).toBe(
    "The qufck brown fox jump",
  );
});

/** CryptKey.bin of a model Excel 16.0.20625 made, holding one Power Query connection. */
const EXCEL_CRYPT_KEY = hex(
  "98bc215d2d8de64ea8e5d038aac94441040000003000000050000000100000000100000007000000ffffffff00000000010200000366000000a40000199bdfb920a149c415a4d562c82640a21c9dc4cb3791c2970069d27bce36fc84eadc5c8f627c4076b14612cb7b2a1c81d11ecf7f2539a0aef70a34bfdacb02000000000098bc215d2d8de64ea8e5d038aac94441",
);
/** That model's data source connection string, as Excel wrote it. */
const EXCEL_CONNECTION_STRING =
  "[EncryptedDataStart]CAAAAAIAAAh5he+UMVGLd1UnHM9HrkmDEKc06R8Deubf26XAO1ajejicBBOnSP4qb71Y9mQGrxso \njjIivr7O5gmD/2ml+Qq/5IyTFNHXU0kbXjk+EpkFTtEXHGqboMw+IOVMLhk9myFtl70mN+JsnAym \n2djqSGAPFiovegGj8ALAWZb4Ltlh5ayH4fumjkmkmQLa2UiGIooBNuA7mtNkc1wgnB1hOMBMwWfs \nd8PC2SyQaqP8BIgUPAEUaj8TBX+7gKSSXRiQjNq5vCxT9HER4A== \n[EncryptedDataEnd]";
const EXCEL_PASSWORD = "CAAAAAAAAACjs9Z31pmXceRZUNUJO0kn \n";
const PLAIN_CONNECTION_STRING =
  "Provider=Microsoft.Mashup.OleDb.1;Data Source=$Workbook$;Location=Sales;Extended Properties=";

it("opens and writes a data source's connection string and password exactly as Excel does", () => {
  const key = cryptKeyBytes(EXCEL_CRYPT_KEY);
  if (key === undefined) throw new Error("the key of Excel's CryptKey.bin did not read");
  expect(to_hex(key)).toBe("97c29137cbc49d1ca24026c862d5a415c449a120b9df9b19");

  expect(decryptDataSourceText(EXCEL_CONNECTION_STRING, key)).toBe(PLAIN_CONNECTION_STRING);
  expect(decryptDataSourceText(EXCEL_PASSWORD, key)).toBe("");
  // With Excel's IVs, encryption gives Excel's bytes back, line breaks included.
  expect(
    encryptDataSourceText(
      PLAIN_CONNECTION_STRING,
      "connectionString",
      key,
      hex("7985ef9431518b77"),
    ),
  ).toBe(EXCEL_CONNECTION_STRING);
  expect(encryptDataSourceText("", "password", key, hex("a3b3d677d6999771"))).toBe(EXCEL_PASSWORD);

  // Another key does not open it, and a block that isn't Base64 is unreadable.
  expect(
    decryptDataSourceText(EXCEL_CONNECTION_STRING, new Uint8Array(24).fill(7)),
  ).toBeUndefined();
  expect(
    decryptDataSourceText("[EncryptedDataStart]not base64![EncryptedDataEnd]", key),
  ).toBeUndefined();
  expect(cryptKeyBytes(new Uint8Array(40))).toBeUndefined();
});
