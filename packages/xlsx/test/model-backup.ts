/*
 * The container of an Excel data model part, `xl/model/item.data`: an
 * Analysis Services backup ([MS-XLDM] 2.1, "Storage Format of the Stream").
 *
 * Layout, each section aligned to a 4,096-byte page (2.1):
 * - the header (2.1.1): a byte order mark, the stream storage signature and
 *   a `BackupLog` element (2.1.1.3), all UTF-16LE;
 * - the files section (2.1.2): the partitions list (2.1.2.1), every file of
 *   the backup, then the backup log (2.1.2.3), each followed by its CRC
 *   marker (2.1.2.2.1.1);
 * - the virtual directory (2.1.3): where each stored file starts and its size.
 *
 * Each file other than the partitions list and the log is stored in blocks of
 * at most 4,096 bytes, each with a 2-byte size and a 2-byte stored size. A
 * block whose stored size equals its size is stored as is, the form Excel
 * itself uses for blocks that Xpress compression (2.7.5) does not shrink, so
 * this writer needs no compressor. The block framing is not in [MS-XLDM]; it
 * was read from the parts Excel 16.0.20625 writes.
 */

/** A file of the backup. */
export interface ModelBackupFile {
  /**
   * Path relative to the server root, with `\` separators. An object's own
   * definition sits beside its folder (`Sales.1.dim.xml` next to `Sales.0.dim`).
   */
  readonly path: string;
  readonly content: Uint8Array;
}

/**
 * A file group of the backup log (2.1.2.3.1.3.1): the files of one Analysis
 * Services object (the database, the cube, a dimension, a measure group, a
 * partition or the MDX script).
 */
export interface ModelBackupGroup {
  /** `SdfFileGroupClassEnum` (2.1.2.3.1.3.1.1). */
  readonly objectClass: number;
  readonly id: string;
  readonly name: string;
  /** `ObjectVersion` of the object, which its file names repeat. */
  readonly objectVersion: number;
  /** Folder of the files, relative to the server root, with `\` separators. */
  readonly folder: string;
  /** The object's `ObjectID`, an upper-case GUID. */
  readonly objectId: string;
  readonly files: readonly ModelBackupFile[];
}

/** The whole backup: the database it holds and its file groups. */
export interface ModelBackup {
  /** The database `ID`, a GUID; the database folder is `<id>.0.db`. */
  readonly databaseId: string;
  /** One `Partition` element (2.1.2.1.1) per table partition. */
  readonly partitions: readonly { readonly objectPath: string; readonly name: string }[];
  readonly groups: readonly ModelBackupGroup[];
}

/** 2.1: every section starts on a page of this size. */
const PAGE_SIZE = 4096;
/** Largest block of a stored file (read from Excel's parts). */
const BLOCK_SIZE = 4096;
const BLOCK_HEADER_SIZE = 4;
const CRC_SIZE = 4;
/** 2.1.1.2. */
const STREAM_STORAGE_SIGNATURE = "STREAM_STORAGE_SIGNATURE_)!@#$%^&*(";
const BYTE_ORDER_MARK = "\uFEFF";
/**
 * The server root that file paths in the log start with (2.1.2.3.1), a folder on the machine that
 * wrote the backup. The engine knows Sheetwrite's models by it: twin of `SERVER_ROOT` in
 * `crates/xlsx/src/data_model/backup.rs`.
 */
const MODEL_SERVER_ROOT = "\\\\?\\C:\\Sheetwrite\\VertiPaq";
/**
 * `LastWriteTime` and the directory timestamps: 2026-01-01T00:00:00Z in
 * 100-nanosecond ticks since 1601, fixed so an export is reproducible.
 */
const FILE_TIME = "134116992000000000";
/**
 * `BackupRestoreSyncVersion` of the header and of the log. [MS-XLDM] says
 * 140 and 1153; Excel 16.0.20625 writes 150 and 11.53, and so does this.
 */
const HEADER_SYNC_VERSION = "150";
const LOG_SYNC_VERSION = "11.53";
/** `ObjectID` of the header: unused, but it MUST be a GUID (2.1.1.3). */
const HEADER_OBJECT_ID = "53DAF767-F2EC-11F1-B1D7-9511A5CB87E2";

let crc_table: Uint32Array | undefined;

/** The CRC marker of 2.1.2.2.1.1: MSB-first CRC-32 (polynomial 0x04C11DB7), complemented. */
function crc_marker(bytes: Uint8Array): number {
  const table = (crc_table ??= build_crc_table());
  let crc = 0xffffffff;
  for (const byte of bytes) {
    crc = ((crc << 8) ^ (table[((crc >>> 24) ^ byte) & 0xff] ?? 0)) >>> 0;
  }
  // Excel stores the complement of the value the pseudocode computes.
  return ~crc >>> 0;
}

function build_crc_table(): Uint32Array {
  const table = new Uint32Array(256);
  for (let index = 0; index < 256; index += 1) {
    let value = index << 24;
    for (let bit = 0; bit < 8; bit += 1) {
      value = value & 0x80000000 ? (value << 1) ^ 0x04c11db7 : value << 1;
    }
    table[index] = value >>> 0;
  }
  return table;
}

function utf16(text: string): Uint8Array {
  const bytes = new Uint8Array(text.length * 2);
  for (let index = 0; index < text.length; index += 1) {
    const unit = text.charCodeAt(index);
    bytes[index * 2] = unit & 0xff;
    bytes[index * 2 + 1] = unit >>> 8;
  }
  return bytes;
}

function escape_text(value: string): string {
  return value.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
}

/** A file in blocks of at most 4,096 bytes, each stored as is. */
function stored_blocks(content: Uint8Array): Uint8Array {
  const block_count = Math.max(1, Math.ceil(content.length / BLOCK_SIZE));
  const stored = new Uint8Array(content.length + block_count * BLOCK_HEADER_SIZE);
  const view = new DataView(stored.buffer);
  let offset = 0;
  for (let block_index = 0; block_index < block_count; block_index += 1) {
    const block = content.subarray(block_index * BLOCK_SIZE, (block_index + 1) * BLOCK_SIZE);
    view.setUint16(offset, block.length, true);
    view.setUint16(offset + 2, block.length, true);
    stored.set(block, offset + BLOCK_HEADER_SIZE);
    offset += BLOCK_HEADER_SIZE + block.length;
  }
  return stored;
}

/** Where one stored file sits in the files section. */
interface StoredFile {
  /** Key shared by the log and the virtual directory. */
  readonly storageName: string;
  /** Bytes in the part, CRC marker included. */
  readonly storedSize: number;
  /** Byte offset from the start of the part. */
  readonly offset: number;
}

/** Storage names are unique keys (2.1.2.3.1.3.1.3); Excel uses random hex, this a counter. */
function storage_name(index: number): string {
  return index.toString(16).toUpperCase().padStart(20, "0");
}

function log_xml(backup: ModelBackup, storage_names: ReadonlyMap<ModelBackupFile, string>): string {
  const groups = backup.groups.map((group) => {
    const folder = `${MODEL_SERVER_ROOT}\\${group.folder}`;
    const files = group.files.map(
      (file) =>
        `<BackupFile><Path>${escape_text(`${MODEL_SERVER_ROOT}\\${file.path}`)}</Path><StoragePath>${storage_names.get(file) ?? ""}</StoragePath><LastWriteTime>${FILE_TIME}</LastWriteTime><Size>${file.content.length}</Size></BackupFile>`,
    );
    return (
      `<FileGroup><Class>${group.objectClass}</Class><ID>${escape_text(group.id)}</ID><Name>${escape_text(group.name)}</Name>` +
      `<ObjectVersion>${group.objectVersion}</ObjectVersion><PersistLocation>0</PersistLocation>` +
      `<PersistLocationPath>${escape_text(folder)}</PersistLocationPath><StorageLocationPath/>` +
      `<ObjectID>${group.objectId}</ObjectID><FileList>${files.join("")}</FileList></FileGroup>`
    );
  });
  return (
    `${BYTE_ORDER_MARK}<BackupLog><BackupRestoreSyncVersion>${LOG_SYNC_VERSION}</BackupRestoreSyncVersion>` +
    `<ServerRoot>${escape_text(MODEL_SERVER_ROOT)}</ServerRoot><SvrEncryptPwdFlag>true</SvrEncryptPwdFlag>` +
    "<ServerEnableBinaryXML>false</ServerEnableBinaryXML><ServerEnableCompression>false</ServerEnableCompression>" +
    "<CompressionFlag>true</CompressionFlag><EncryptionFlag>false</EncryptionFlag>" +
    `<ObjectName>Microsoft_SQLServer_AnalysisServices</ObjectName><ObjectId>${backup.databaseId}</ObjectId>` +
    "<Write>ReadWrite</Write><OlapInfo>false</OlapInfo><Collations/><Languages><Language>1033</Language></Languages>" +
    `<FileGroups>${groups.join("")}</FileGroups></BackupLog>`
  );
}

function partitions_xml(backup: ModelBackup): string {
  const partitions = backup.partitions.map(
    (partition) =>
      `<Partition><ObjectPath>${escape_text(partition.objectPath)}</ObjectPath><Name>${escape_text(partition.name)}</Name><DataSize>0</DataSize><Location/><DataSourceID/><DataSourceName/><ConnectionString/></Partition>`,
  );
  return `${BYTE_ORDER_MARK}<Partitions>${partitions.join("")}</Partitions>`;
}

function directory_xml(files: readonly StoredFile[]): string {
  const entries = files.map(
    (file) =>
      `<BackupFile><Path>${file.storageName}</Path><Size>${file.storedSize}</Size><m_cbOffsetHeader>${file.offset}</m_cbOffsetHeader><Delete>false</Delete><CreatedTimestamp>${FILE_TIME}</CreatedTimestamp><Access>${FILE_TIME}</Access><LastWriteTime>${FILE_TIME}</LastWriteTime></BackupFile>`,
  );
  return `<VirtualDirectory>${entries.join("")}</VirtualDirectory>`;
}

function header_xml(directory_offset: number, directory_size: number, file_count: number): string {
  return (
    `${BYTE_ORDER_MARK}${STREAM_STORAGE_SIGNATURE}<BackupLog><BackupRestoreSyncVersion>${HEADER_SYNC_VERSION}</BackupRestoreSyncVersion>` +
    "<Fault>false</Fault><faultcode>43981</faultcode><ErrorCode>true</ErrorCode><EncryptionFlag>false</EncryptionFlag>" +
    "<EncryptionKey>6</EncryptionKey><ApplyCompression>true</ApplyCompression>" +
    `<m_cbOffsetHeader>${directory_offset}</m_cbOffsetHeader><DataSize>${directory_size}</DataSize>` +
    `<Files>${file_count}</Files><ObjectID>${HEADER_OBJECT_ID}</ObjectID><m_cbOffsetData>${PAGE_SIZE}</m_cbOffsetData></BackupLog>`
  );
}

function padded_length(length: number): number {
  return Math.ceil(length / PAGE_SIZE) * PAGE_SIZE;
}

/** The bytes of `xl/model/item.data` for `backup`. */
export function writeModelBackup(backup: ModelBackup): Uint8Array {
  const pieces: Uint8Array[] = [];
  const stored: StoredFile[] = [];
  const storage_names = new Map<ModelBackupFile, string>();
  let section_length = 0;
  const append = (storage: string, bytes: Uint8Array): void => {
    const marker = new Uint8Array(CRC_SIZE);
    new DataView(marker.buffer).setUint32(0, crc_marker(bytes), true);
    stored.push({
      storageName: storage,
      storedSize: bytes.length + CRC_SIZE,
      offset: PAGE_SIZE + section_length,
    });
    pieces.push(bytes, marker);
    section_length += bytes.length + CRC_SIZE;
  };

  append("PARTITIONS", utf16(partitions_xml(backup)));
  let index = 1;
  for (const group of backup.groups) {
    for (const file of group.files) {
      const name = storage_name(index);
      index += 1;
      storage_names.set(file, name);
      append(name, stored_blocks(file.content));
    }
  }
  append("LOG", utf16(log_xml(backup, storage_names)));

  const directory_offset = PAGE_SIZE + padded_length(section_length);
  const directory = utf16(directory_xml(stored));
  const header = utf16(header_xml(directory_offset, directory.length, stored.length));
  const part = new Uint8Array(directory_offset + padded_length(directory.length));
  part.set(header, 0);
  let offset = PAGE_SIZE;
  for (const piece of pieces) {
    part.set(piece, offset);
    offset += piece.length;
  }
  part.set(directory, directory_offset);
  return part;
}
