//! The part of the ZIP format workbooks use: stored and deflated entries on one disk, without
//! ZIP64 or encryption.

mod checksum;
mod inflater;
pub(crate) mod reader;
pub(crate) mod rewriter;
pub(crate) mod writer;

use std::io::{ErrorKind, Read};

use crate::error::{Error, Result, ZipFault};

const LOCAL_SIGNATURE: u32 = 0x0403_4b50;
const DIRECTORY_SIGNATURE: u32 = 0x0201_4b50;
const END_SIGNATURE: u32 = 0x0605_4b50;
const DESCRIPTOR_SIGNATURE: u32 = 0x0807_4b50;

const METHOD_STORED: u16 = 0;
const METHOD_DEFLATED: u16 = 8;

const FLAG_ENCRYPTED: u16 = 1;
/// The sizes and the checksum follow the data instead of standing in the local header.
const FLAG_DESCRIPTOR: u16 = 1 << 3;
const FLAG_UTF8: u16 = 1 << 11;

/// Fills `target`; a file that ends first is cut short.
fn read_exact(file: &mut impl Read, target: &mut [u8]) -> Result<()> {
    file.read_exact(target).map_err(|error| {
        if error.kind() == ErrorKind::UnexpectedEof {
            ZipFault::Truncated.into()
        } else {
            Error::from(error)
        }
    })
}
