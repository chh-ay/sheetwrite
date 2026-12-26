use super::pieces::{Piece, Pieces};

fn pieces(code: &str) -> Vec<Piece> {
    Pieces::of(code.as_bytes())
        .map(|(_, piece)| piece)
        .collect()
}

/// Recorded in Excel 16.0.20625: `0_;;-0` has two sections, and `0\;;-0` shows a semicolon.
#[test]
fn a_semicolon_behind_a_gap_a_fill_or_a_backslash_ends_no_section() {
    for (code, taken) in [
        ("0_;;-0", Piece::Gap(2..3)),
        ("0*;;-0", Piece::Fill(2..3)),
        ("0\\;;-0", Piece::Text(2..3)),
        ("0\";\";-0", Piece::Text(2..3)),
    ] {
        let found = pieces(code);
        assert_eq!(found[1], taken, "{code}");
        assert_eq!(found[2], Piece::SectionEnd, "{code}");
        assert_eq!(found.len(), 5, "{code}");
    }
}

#[test]
fn a_code_that_stops_in_the_middle_still_has_pieces() {
    assert_eq!(pieces("0_"), [Piece::Character(b'0'), Piece::Gap(2..2)]);
    assert_eq!(pieces("\\"), [Piece::Text(1..1)]);
    assert_eq!(pieces("\"km"), [Piece::Text(1..3)]);
    assert_eq!(pieces("[h"), [Piece::OpenBracket, Piece::Character(b'h')]);
}

#[test]
fn a_long_character_is_one_piece() {
    assert_eq!(pieces("_€é"), [Piece::Gap(1..4), Piece::Character(0xC3)]);
}
