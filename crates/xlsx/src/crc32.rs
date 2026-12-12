//! CRC-32 (IEEE), eight bytes per step. The tables are built when a reader or
//! writer starts, not stored in the binary: 8 KiB of constants would cost the
//! lazily loaded module more bytes than the rest of this file.

const POLYNOMIAL: u32 = 0xedb8_8320;
const TABLE_COUNT: usize = 8;

type Tables = [[u32; 256]; TABLE_COUNT];

/// A running CRC-32 that can be restarted for the next entry.
#[derive(Debug)]
pub(crate) struct Crc32 {
    /// `tables[k][byte]` is the CRC of `byte` followed by `k` zero bytes.
    tables: Box<Tables>,
    register: u32,
}

impl Crc32 {
    pub(crate) fn new() -> Self {
        let mut tables: Box<Tables> = Box::new([[0; 256]; TABLE_COUNT]);
        for (byte, entry) in (0_u32..).zip(tables[0].iter_mut()) {
            *entry = (0..8).fold(byte, |value, _| shift_out_bit(value));
        }
        for table in 1..TABLE_COUNT {
            for byte in 0..256 {
                let shorter = tables[table - 1][byte];
                tables[table][byte] = (shorter >> 8) ^ tables[0][low_byte(shorter)];
            }
        }
        Self {
            tables,
            register: u32::MAX,
        }
    }

    /// Starts the next checksum.
    pub(crate) const fn reset(&mut self) {
        self.register = u32::MAX;
    }

    /// The checksum of the bytes seen since the last reset.
    pub(crate) const fn value(&self) -> u32 {
        !self.register
    }

    pub(crate) fn update(&mut self, bytes: &[u8]) {
        self.register = update_register(&self.tables, self.register, bytes);
    }
}

/// One step of the bitwise CRC: the low bit leaves and, when set, the polynomial comes in.
const fn shift_out_bit(value: u32) -> u32 {
    if value & 1 == 1 {
        POLYNOMIAL ^ (value >> 1)
    } else {
        value >> 1
    }
}

fn low_byte(value: u32) -> usize {
    usize::from(value.to_le_bytes()[0])
}

/// The hot loop, on plain slices: the compiler sees every input and proves each table index.
fn update_register(tables: &Tables, start: u32, bytes: &[u8]) -> u32 {
    let mut register = start;
    let (words, remainder) = bytes.as_chunks::<TABLE_COUNT>();
    for [first, second, third, fourth, fifth, sixth, seventh, eighth] in words.iter().copied() {
        let [low, mid_low, mid_high, high] =
            (register ^ u32::from_le_bytes([first, second, third, fourth])).to_le_bytes();
        register = tables[7][usize::from(low)]
            ^ tables[6][usize::from(mid_low)]
            ^ tables[5][usize::from(mid_high)]
            ^ tables[4][usize::from(high)]
            ^ tables[3][usize::from(fifth)]
            ^ tables[2][usize::from(sixth)]
            ^ tables[1][usize::from(seventh)]
            ^ tables[0][usize::from(eighth)];
    }
    for byte in remainder {
        register = tables[0][low_byte(register) ^ usize::from(*byte)] ^ (register >> 8);
    }
    register
}
