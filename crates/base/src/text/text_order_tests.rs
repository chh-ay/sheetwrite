use std::cmp::Ordering::{self, Equal, Less};

use crate::text::compare_texts;
use crate::text::push_text_key;

type Pair = (&'static str, &'static str, Ordering);

/// Pairs that hold one rule each, found from what Excel 16.0.20625 answers.
const PAIRS: &[Pair] = &[
    // Letters decide before accents, and accents before form.
    ("cote", "côte", Less),
    ("côte", "coter", Less),
    ("áa", "ab", Less),
    ("aá", "áa", Less),
    ("ａá", "aà", Less),
    ("a", "ａ", Less),
    // Capitals and written-out accents are the same letter.
    ("ÉTÉ", "été", Equal),
    ("caf\u{e9}", "cafe\u{301}", Equal),
    ("a\u{301}\u{323}", "ạ\u{301}", Equal),
    ("οσ", "ος", Equal),
    // Characters that read as several letters.
    ("straße", "strasse", Equal),
    ("ægir", "aegir", Equal),
    ("ﬁx", "fix", Equal),
    // Hyphens and apostrophes only break ties: the later one first.
    ("coop", "co-op", Less),
    ("co-op", "cop", Less),
    ("aa-", "a-a", Less),
    ("a'", "a-", Less),
    // Ignored characters.
    ("co\u{ad}op", "coop", Equal),
    ("❤\u{fe0f}", "❤", Equal),
    // Japanese: size, script, and signs that repeat what stands before them.
    ("ァ", "ア", Less),
    ("カ", "か", Less),
    ("カア", "カー", Less),
    ("カー", "カイ", Less),
    ("佐々", "佐a", Less),
    ("가가", "가々", Less),
    // Signs, digits, letters, emoji, Hangul, ideographs.
    (" ", "!", Less),
    (">", "0", Less),
    ("9", "a", Less),
    ("z", "я", Less),
    ("я", "😀", Less),
    ("😀", "가", Less),
    ("힣", "一", Less),
];

fn key(text: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    push_text_key(text, &mut bytes);
    bytes
}

/// An accent written as a character of its own takes another path to the key.
#[test]
fn a_letter_and_its_written_out_accent_have_one_key_at_every_place() {
    for letters_before in 0..200 {
        let start = "é".repeat(letters_before % 3) + &"a".repeat(letters_before);
        let [short, written_out] = ["é", "e\u{301}"].map(|accented| format!("{start}{accented}b"));
        assert_eq!(key(&short), key(&written_out), "{short}");
        assert!(key(&format!("{start}eb")) < key(&short), "{short}");
    }
}

#[test]
fn every_mark_on_a_letter_counts() {
    let [fewer, more] = [257, 258].map(|count| format!("e{}", "\u{1dca}".repeat(count)));

    assert_eq!(compare_texts(&fewer, &more), Less);
}

#[test]
fn texts_compare_as_in_excel() {
    for &(left, right, expected) in PAIRS {
        assert_eq!(compare_texts(left, right), expected, "{left} and {right}");
        assert_eq!(
            compare_texts(right, left),
            expected.reverse(),
            "{right} and {left}"
        );
        assert_eq!(
            key(left).cmp(&key(right)),
            expected,
            "keys of {left} and {right}"
        );
    }
}
