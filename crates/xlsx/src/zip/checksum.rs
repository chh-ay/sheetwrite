//! CRC-32, sixteen bytes per step.

const POLYNOMIAL: u32 = 0xedb8_8320;
const STEP_BYTES: usize = 16;

/// `self.0[zeros][byte]` is the checksum register after `byte` and then `zeros` zero bytes.
// Built at run time: as constants the tables would add 16 KiB to the WebAssembly module.
pub(super) struct ChecksumTables(Box<[[u32; 256]; STEP_BYTES]>);

/// The checksum of the bytes seen so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Checksum {
    register: u32,
}

impl Checksum {
    pub(super) const EMPTY: Self = Self { register: u32::MAX };

    pub(super) const fn value(self) -> u32 {
        !self.register
    }
}

impl ChecksumTables {
    pub(super) fn new() -> Self {
        let mut tables = Box::new([[0; 256]; STEP_BYTES]);
        for (byte, entry) in (0_u32..).zip(&mut tables[0]) {
            *entry = (0..8).fold(byte, |register, _bit| shift_out_bit(register));
        }
        for zeros in 1..STEP_BYTES {
            for byte in 0..256 {
                let shorter = tables[zeros - 1][byte];
                tables[zeros][byte] = (shorter >> 8) ^ tables[0][low_byte(shorter)];
            }
        }
        Self(tables)
    }

    /// The checksum of what `before` covers followed by `bytes`.
    pub(super) fn extend(&self, before: Checksum, bytes: &[u8]) -> Checksum {
        let tables = &*self.0;
        let mut register = before.register;
        let (steps, rest) = bytes.as_chunks::<STEP_BYTES>();
        for step in steps {
            let mixed = register ^ u32::from_le_bytes([step[0], step[1], step[2], step[3]]);
            let [first, second, third, fourth] = mixed.to_le_bytes();
            register = tables[15][usize::from(first)]
                ^ tables[14][usize::from(second)]
                ^ tables[13][usize::from(third)]
                ^ tables[12][usize::from(fourth)];
            for (table, byte) in tables[..12].iter().rev().zip(&step[4..]) {
                register ^= table[usize::from(*byte)];
            }
        }
        for byte in rest {
            register = tables[0][low_byte(register) ^ usize::from(*byte)] ^ (register >> 8);
        }
        Checksum { register }
    }
}

const fn shift_out_bit(register: u32) -> u32 {
    if register & 1 == 1 {
        POLYNOMIAL ^ (register >> 1)
    } else {
        register >> 1
    }
}

fn low_byte(value: u32) -> usize {
    usize::from(value.to_le_bytes()[0])
}
