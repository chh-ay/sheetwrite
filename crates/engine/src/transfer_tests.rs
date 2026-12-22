use std::cell::RefCell;

use crate::transfer::{Reader, TransferSource, Writer};

const TAG: u32 = 7;

struct RecordedBytes {
    bytes: Vec<u8>,
    chunks: RefCell<Vec<usize>>,
}

impl TransferSource for RecordedBytes {
    fn byte_length(&self) -> usize {
        self.bytes.len()
    }

    fn copy_chunk(&self, offset: usize, chunk: &mut [u8]) {
        self.chunks.borrow_mut().push(chunk.len());
        self.bytes.copy_chunk(offset, chunk);
    }
}

#[test]
fn a_transfer_of_several_chunks_reads_back_whole() {
    // The writer packs zeros, and an odd length puts values across chunk ends.
    let long: Vec<u8> = (0..200_001_u32).map(|at| (at % 251) as u8 + 1).collect();
    let mut out = Writer::new(TAG);
    out.bytes(&long);
    out.u64(u64::MAX);
    out.text("end");
    let source = RecordedBytes {
        bytes: out.0,
        chunks: RefCell::new(Vec::new()),
    };

    let mut input = Reader::new(&source, TAG).unwrap();
    assert_eq!(input.bytes().unwrap(), long);
    assert_eq!(input.u64().unwrap(), u64::MAX);
    assert_eq!(input.text().unwrap(), "end");
    input.finish().unwrap();

    let chunks = source.chunks.borrow();
    assert_eq!(chunks.iter().sum::<usize>(), source.bytes.len());
    assert!(chunks.len() > 2, "{chunks:?}");
}

#[test]
fn a_transfer_that_ends_early_is_refused() {
    let mut out = Writer::new(TAG);
    out.text("cut short");
    let whole = out.0;

    for length in 0..whole.len() {
        let source = &whole[..length];
        let read = Reader::new(&source, TAG).and_then(|mut input| input.text());
        assert!(read.is_err(), "{length} of {} bytes", whole.len());
    }
}
