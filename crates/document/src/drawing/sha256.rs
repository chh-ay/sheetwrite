//! SHA-256 as in FIPS 180-4, for the ids of images.

use sheetwrite_base::number::number_conversion::u64_from_usize;

const INITIAL_STATE: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];

const ROUND_CONSTANTS: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

const BLOCK_BYTES: usize = 64;
const LENGTH_BYTES: usize = 8;

pub(crate) fn sha256(bytes: &[u8]) -> [u8; 32] {
    let (blocks, rest) = bytes.as_chunks::<BLOCK_BYTES>();
    let before_end = blocks.iter().fold(INITIAL_STATE, compressed);

    // The text ends with a one bit, zeros and its length in bits.
    let mut end = rest.to_vec();
    end.push(0x80);
    while end.len() % BLOCK_BYTES != BLOCK_BYTES - LENGTH_BYTES {
        end.push(0);
    }

    let bit_count = u64_from_usize(bytes.len()) * 8;
    end.extend(bit_count.to_be_bytes());

    let state = end.as_chunks().0.iter().fold(before_end, compressed);

    let mut digest = [0; 32];
    for (target, word) in digest.as_chunks_mut().0.iter_mut().zip(state) {
        *target = word.to_be_bytes();
    }

    digest
}

fn compressed(state: [u32; 8], block: &[u8; BLOCK_BYTES]) -> [u32; 8] {
    // The next 16 words of the message schedule; the oldest one is at `round % 16`.
    let mut schedule = [0; 16];
    for (word, bytes) in schedule.iter_mut().zip(block.as_chunks().0) {
        *word = u32::from_be_bytes(*bytes);
    }

    // The standard calls these words a to h.
    let mut words = state;

    for (round, constant) in ROUND_CONSTANTS.into_iter().enumerate() {
        let word = schedule[round % 16];
        let [first, second, third, _, fifth, sixth, seventh, eighth] = words;

        let sum = eighth
            .wrapping_add(fifth.rotate_right(6) ^ fifth.rotate_right(11) ^ fifth.rotate_right(25))
            .wrapping_add((fifth & sixth) ^ (!fifth & seventh))
            .wrapping_add(constant)
            .wrapping_add(word);
        let rotated = first.rotate_right(2) ^ first.rotate_right(13) ^ first.rotate_right(22);
        let majority = (first & second) ^ (first & third) ^ (second & third);

        words.rotate_right(1);
        words[0] = sum.wrapping_add(rotated).wrapping_add(majority);
        words[4] = words[4].wrapping_add(sum);

        let (early, late) = (schedule[(round + 1) % 16], schedule[(round + 14) % 16]);
        schedule[round % 16] = word
            .wrapping_add(early.rotate_right(7) ^ early.rotate_right(18) ^ (early >> 3))
            .wrapping_add(schedule[(round + 9) % 16])
            .wrapping_add(late.rotate_right(17) ^ late.rotate_right(19) ^ (late >> 10));
    }

    for (word, added) in words.iter_mut().zip(state) {
        *word = word.wrapping_add(added);
    }

    words
}

#[cfg(test)]
mod tests;
