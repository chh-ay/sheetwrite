use super::sha256;

fn hex(bytes: &[u8]) -> String {
    let digits = sha256(bytes).map(|byte| format!("{byte:02x}"));
    digits.concat()
}

/// The examples that NIST publishes, and lengths around the end of a block.
#[test]
fn gives_the_published_digests() {
    let two_blocks = "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
    let many_blocks = "a".repeat(1_000_000);
    let cases = [
        (
            "",
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        ),
        (
            "abc",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
        (
            two_blocks,
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
        ),
        (
            &many_blocks,
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0",
        ),
    ];

    for (text, digest) in cases {
        assert_eq!(hex(text.as_bytes()), digest);
    }
}
