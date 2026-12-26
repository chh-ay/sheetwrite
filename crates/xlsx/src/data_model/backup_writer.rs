//! Writes the archive that `backup` reads ([MS-XLDM] 2.1). No block is compressed, which is a form
//! that Excel uses too.

use std::io::Write;

use super::backup::SERVER_ROOT;
use crate::error::Result;
use crate::xml::writer::{Element, OpenTag, XmlValue};
use sheetwrite_base::number_conversion::{u16_from_usize, usize_from_u32};

const PAGE_BYTES: usize = 4096;
const BLOCK_BYTES: usize = 4096;
const BLOCK_HEADER_BYTES: usize = 4;
const CHECKSUM_BYTES: usize = 4;
const BYTE_ORDER_MARK: char = '\u{feff}';
const SIGNATURE: &str = "STREAM_STORAGE_SIGNATURE_)!@#$%^&*(";
/// 2026-01-01 in steps of 100 nanoseconds since 1601. It never changes, so equal models are equal
/// files.
const FILE_TIME: &str = "134116992000000000";
/// Nobody reads it, but it has to be a GUID.
const HEADER_ID: &str = "53DAF767-F2EC-11F1-B1D7-9511A5CB87E2";

/// The paths are relative to the server's folder, with `\\` between the folders.
#[derive(Debug)]
pub(super) struct NewBackup {
    pub(super) database: String,
    pub(super) partitions: Vec<NewPartition>,
    pub(super) groups: Vec<FileGroup>,
}

#[derive(Debug)]
pub(super) struct NewPartition {
    pub(super) object_path: String,
    pub(super) name: String,
}

/// The files of one object of the server, such as a table or the measures.
#[derive(Debug)]
pub(super) struct FileGroup {
    /// The number of `SdfFileGroupClassEnum`.
    pub(super) class: u32,
    pub(super) id: String,
    pub(super) name: String,
    pub(super) version: u32,
    pub(super) folder: String,
    pub(super) object_id: String,
    pub(super) files: Vec<NewFile>,
}

#[derive(Debug)]
pub(super) struct NewFile {
    pub(super) path: String,
    /// All files are held until the last one is packed, so none keeps spare room.
    pub(super) content: Box<[u8]>,
}

impl NewFile {
    pub(super) fn new(path: String, content: Vec<u8>) -> Self {
        Self {
            path,
            content: content.into_boxed_slice(),
        }
    }
}

struct Listed {
    name: String,
    offset: usize,
    stored_bytes: usize,
}

/// Where each file goes is known before the first byte is written, because nothing is compressed.
struct Directory {
    files: Vec<Listed>,
    end: usize,
}

impl Directory {
    const fn new() -> Self {
        Self {
            files: Vec::new(),
            end: PAGE_BYTES,
        }
    }

    fn add(&mut self, name: String, bytes: usize) {
        let stored_bytes = bytes + CHECKSUM_BYTES;
        self.files.push(Listed {
            name,
            offset: self.end,
            stored_bytes,
        });
        self.end += stored_bytes;
    }

    fn xml(&self) -> String {
        let mut xml = String::new();
        let mut directory = OpenTag::new(&mut xml, "VirtualDirectory").content();
        for file in &self.files {
            let mut element = directory.child("BackupFile").content();
            field(&mut element, "Path", file.name.as_str());
            field(&mut element, "Size", file.stored_bytes);
            field(&mut element, "m_cbOffsetHeader", file.offset);
            field(&mut element, "Delete", "false");
            for time in ["CreatedTimestamp", "Access", "LastWriteTime"] {
                field(&mut element, time, FILE_TIME);
            }
        }

        directory.end();
        xml
    }
}

impl NewBackup {
    pub(super) fn write_to(&self, out: &mut impl Write) -> Result<()> {
        let partitions = utf16(&self.partitions_xml());
        let log = utf16(&self.log_xml());
        let mut directory = Directory::new();
        directory.add("PARTITIONS".to_owned(), partitions.len());
        for (number, file) in self.files().enumerate() {
            directory.add(storage_name(number), stored_bytes(file.content.len()));
        }
        directory.add("LOG".to_owned(), log.len());

        let directory_offset = directory.end.next_multiple_of(PAGE_BYTES);
        let list = utf16(&directory.xml());
        let header = utf16(&header_xml(
            directory_offset,
            list.len(),
            directory.files.len(),
        ));
        out.write_all(&header)?;
        fill_page(out, header.len())?;

        write_with_checksum(out, &partitions)?;
        for file in self.files() {
            write_blocks(out, &file.content)?;
        }
        write_with_checksum(out, &log)?;
        fill_page(out, directory.end)?;

        out.write_all(&list)?;
        fill_page(out, list.len())
    }

    fn files(&self) -> impl Iterator<Item = &NewFile> {
        self.groups.iter().flat_map(|group| &group.files)
    }

    fn partitions_xml(&self) -> String {
        let mut xml = String::from(BYTE_ORDER_MARK);
        let mut list = OpenTag::new(&mut xml, "Partitions").content();
        for partition in &self.partitions {
            let mut element = list.child("Partition").content();
            field(&mut element, "ObjectPath", partition.object_path.as_str());
            field(&mut element, "Name", partition.name.as_str());
            element.fixed(
                "<DataSize>0</DataSize><Location/><DataSourceID/><DataSourceName/><ConnectionString/>",
            );
        }

        list.end();
        xml
    }

    fn log_xml(&self) -> String {
        let mut xml = String::from(BYTE_ORDER_MARK);
        let mut log = OpenTag::new(&mut xml, "BackupLog").content();
        field(&mut log, "BackupRestoreSyncVersion", "11.53");
        field(&mut log, "ServerRoot", SERVER_ROOT);
        log.fixed(
            "<SvrEncryptPwdFlag>true</SvrEncryptPwdFlag>\
             <ServerEnableBinaryXML>false</ServerEnableBinaryXML>\
             <ServerEnableCompression>false</ServerEnableCompression>\
             <CompressionFlag>true</CompressionFlag><EncryptionFlag>false</EncryptionFlag>\
             <ObjectName>Microsoft_SQLServer_AnalysisServices</ObjectName>",
        );
        field(&mut log, "ObjectId", self.database.as_str());
        log.fixed(
            "<Write>ReadWrite</Write><OlapInfo>false</OlapInfo><Collations/>\
             <Languages><Language>1033</Language></Languages>",
        );

        let mut numbers = 0..;
        let mut groups = log.child("FileGroups").content();
        for group in &self.groups {
            group.write_into(&mut groups, &mut numbers);
        }

        groups.end();
        log.end();
        xml
    }
}

impl FileGroup {
    fn write_into(&self, list: &mut Element<'_>, numbers: &mut impl Iterator<Item = usize>) {
        let mut group = list.child("FileGroup").content();
        field(&mut group, "Class", self.class);
        field(&mut group, "ID", self.id.as_str());
        field(&mut group, "Name", self.name.as_str());
        field(&mut group, "ObjectVersion", self.version);
        group.fixed("<PersistLocation>0</PersistLocation>");
        field(
            &mut group,
            "PersistLocationPath",
            on_server(&self.folder).as_str(),
        );
        group.fixed("<StorageLocationPath/>");
        field(&mut group, "ObjectID", self.object_id.as_str());

        let mut files = group.child("FileList").content();
        for (file, number) in self.files.iter().zip(numbers) {
            let mut element = files.child("BackupFile").content();
            field(&mut element, "Path", on_server(&file.path).as_str());
            field(&mut element, "StoragePath", storage_name(number).as_str());
            field(&mut element, "LastWriteTime", FILE_TIME);
            field(&mut element, "Size", file.content.len());
        }
    }
}

fn field(parent: &mut Element<'_>, name: &'static str, value: impl XmlValue) {
    parent.child(name).text(value);
}

fn on_server(path: &str) -> String {
    format!(r"{SERVER_ROOT}\{path}")
}

/// What the log and the directory call the file with this number.
fn storage_name(number: usize) -> String {
    format!("{:020X}", number + 1)
}

fn header_xml(directory_offset: usize, directory_bytes: usize, file_count: usize) -> String {
    let mut xml = String::from(BYTE_ORDER_MARK);
    xml.push_str(SIGNATURE);
    let mut header = OpenTag::new(&mut xml, "BackupLog").content();
    header.fixed(
        "<BackupRestoreSyncVersion>150</BackupRestoreSyncVersion><Fault>false</Fault>\
         <faultcode>43981</faultcode><ErrorCode>true</ErrorCode>\
         <EncryptionFlag>false</EncryptionFlag><EncryptionKey>6</EncryptionKey>\
         <ApplyCompression>true</ApplyCompression>",
    );
    field(&mut header, "m_cbOffsetHeader", directory_offset);
    field(&mut header, "DataSize", directory_bytes);
    field(&mut header, "Files", file_count);
    field(&mut header, "ObjectID", HEADER_ID);
    field(&mut header, "m_cbOffsetData", PAGE_BYTES);
    header.end();
    xml
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// An empty file has one empty block.
fn stored_bytes(content_bytes: usize) -> usize {
    let block_count = content_bytes.div_ceil(BLOCK_BYTES).max(1);
    content_bytes + block_count * BLOCK_HEADER_BYTES
}

fn write_blocks(out: &mut impl Write, content: &[u8]) -> Result<()> {
    let mut checksum = Checksum::new();
    let empty = content.is_empty().then_some(content);
    for block in content.chunks(BLOCK_BYTES).chain(empty) {
        let size = u16_from_usize(block.len()).to_le_bytes();
        // Its size, and its size as it is stored.
        for bytes in [&size, &size, block] {
            checksum.add(bytes);
            out.write_all(bytes)?;
        }
    }

    Ok(out.write_all(&checksum.finish())?)
}

fn write_with_checksum(out: &mut impl Write, content: &[u8]) -> Result<()> {
    let mut checksum = Checksum::new();
    checksum.add(content);
    out.write_all(content)?;
    Ok(out.write_all(&checksum.finish())?)
}

fn fill_page(out: &mut impl Write, written: usize) -> Result<()> {
    let missing = written.next_multiple_of(PAGE_BYTES) - written;
    Ok(out.write_all(&[0; PAGE_BYTES][..missing])?)
}

/// CRC-32 with the highest bit first, as in bzip2. The ZIP format's has the lowest bit first.
struct Checksum(u32);

impl Checksum {
    const POLYNOMIAL: u32 = 0x04c1_1db7;
    const TABLE: [u32; 256] = Self::table();

    const fn new() -> Self {
        Self(u32::MAX)
    }

    const fn table() -> [u32; 256] {
        let mut table = [0; 256];
        let mut byte = 0_u32;
        while byte < 256 {
            let mut value = byte << 24;
            let mut bit = 0;
            while bit < 8 {
                let carry = value >> 31;
                value = (value << 1) ^ (carry * Self::POLYNOMIAL);
                bit += 1;
            }
            table[usize_from_u32(byte)] = value;
            byte += 1;
        }
        table
    }

    fn add(&mut self, bytes: &[u8]) {
        for byte in bytes {
            let [highest, ..] = self.0.to_be_bytes();
            self.0 = self.0 << 8 ^ Self::TABLE[usize::from(highest ^ byte)];
        }
    }

    const fn finish(self) -> [u8; 4] {
        (!self.0).to_le_bytes()
    }
}
