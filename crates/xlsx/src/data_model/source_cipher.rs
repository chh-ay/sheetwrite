//! The connection text of a query's data source, which Excel encrypts ([MS-XLDM] 2.6.2). This isn't
//! security: the key lies in the same part, in the clear.
//!
//! The specification doesn't give the form of the text. As Excel 16.0.20625 writes it, it's Base64
//! of the length of the starting block, a number for the kind of text, the starting block, and the
//! text as UTF-16 with a 0 at its end, encrypted with Triple DES in CBC mode.

use sheetwrite_base::number_conversion::{u16_from_usize, usize_from_u32};

use des::cipher::{Array, BlockCipherEncrypt, KeyInit};
use des::TdesEde3;

const BLOCK_BYTES: usize = 8;
const LINE_CHARACTERS: usize = 76;
const CONNECTION: u32 = 0x0800_0002;
const PASSWORD: u32 = 0;

/// `CryptKey.bin` of a model that Excel made. It doesn't depend on what the model holds.
pub(super) const KEY_FILE: [u8; 144] = [
    0x98, 0xBC, 0x21, 0x5D, 0x2D, 0x8D, 0xE6, 0x4E, 0xA8, 0xE5, 0xD0, 0x38, 0xAA, 0xC9, 0x44, 0x41,
    0x04, 0x00, 0x00, 0x00, 0x30, 0x00, 0x00, 0x00, 0x50, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x00, 0x00, 0x07, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x00,
    0x01, 0x02, 0x00, 0x00, 0x03, 0x66, 0x00, 0x00, 0x00, 0xA4, 0x00, 0x00, 0x89, 0x75, 0xB9, 0x0E,
    0x08, 0xAE, 0x3E, 0xA2, 0x4C, 0xC7, 0x5D, 0x34, 0x31, 0x02, 0x7F, 0xEC, 0x79, 0xBF, 0xD9, 0x20,
    0x08, 0xEA, 0x70, 0x85, 0x00, 0x04, 0xB6, 0xC0, 0x4B, 0x4F, 0x15, 0xF1, 0x48, 0x05, 0x4F, 0x0A,
    0xE4, 0x6D, 0xFF, 0x61, 0x9C, 0xAD, 0x6F, 0xE7, 0x3C, 0xD8, 0x4D, 0x54, 0x52, 0x21, 0xEC, 0x38,
    0x7E, 0x0D, 0xC8, 0x54, 0xFD, 0x2E, 0x53, 0x96, 0x2C, 0x1D, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x98, 0xBC, 0x21, 0x5D, 0x2D, 0x8D, 0xE6, 0x4E, 0xA8, 0xE5, 0xD0, 0x38, 0xAA, 0xC9, 0x44, 0x41,
];
/// Where the key lies in [`KEY_FILE`], its last byte first.
const KEY_START: usize = 60;
const KEY_BYTES: usize = 24;

/// The connection of the query `name`, in the form that Excel gives a connection text.
pub(super) fn sealed_connection(name: &str, starting_block: u64) -> String {
    let text = format!(
        "Provider=Microsoft.Mashup.OleDb.1;Data Source=$Workbook$;Location={name};\
         Extended Properties="
    );
    let sealed = seal(&text, CONNECTION, starting_block);
    format!("[EncryptedDataStart]{sealed}[EncryptedDataEnd]")
}

pub(super) fn sealed_empty_password(starting_block: u64) -> String {
    seal("", PASSWORD, starting_block)
}

fn seal(text: &str, kind: u32, starting_block: u64) -> String {
    let mut plain: Vec<u8> = text
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    // Each byte of the padding says how long it is, and there is always some.
    let padded = (plain.len() + 1).next_multiple_of(BLOCK_BYTES);
    let padding = u16_from_usize(padded - plain.len()).to_le_bytes()[0];
    plain.resize(padded, padding);

    let mut sealed = Vec::with_capacity(plain.len() + 3 * BLOCK_BYTES);
    sealed.extend(8_u32.to_le_bytes());
    sealed.extend(kind.to_le_bytes());
    sealed.extend(starting_block.to_be_bytes());

    let mut key = [0; KEY_BYTES];
    key.copy_from_slice(&KEY_FILE[KEY_START..KEY_START + KEY_BYTES]);
    key.reverse();
    let cipher = TdesEde3::new(&Array(key));
    let mut last = starting_block;
    for block in plain.as_chunks::<BLOCK_BYTES>().0 {
        let mut mixed = Array((u64::from_be_bytes(*block) ^ last).to_be_bytes());
        cipher.encrypt_block(&mut mixed);
        last = u64::from_be_bytes(mixed.0);
        sealed.extend(mixed.0);
    }
    in_lines(&sealed)
}

/// Base64 in lines as Excel breaks them.
fn in_lines(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for three in bytes.chunks(3) {
        let byte = |index: usize| u32::from(three.get(index).copied().unwrap_or(0));
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for (index, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            let digit = DIGITS[usize_from_u32(bits >> shift & 63)];
            text.push(if index <= three.len() {
                char::from(digit)
            } else {
                '='
            });
        }
    }

    let mut lines = String::new();
    for line in text.as_bytes().chunks(LINE_CHARACTERS) {
        lines.extend(line.iter().copied().map(char::from));
        lines.push_str(" \n");
    }
    lines
}
