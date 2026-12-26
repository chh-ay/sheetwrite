use std::borrow::Cow;

use crate::json::JsonError;
use crate::json::JsonKind;
use crate::json::JsonReader;

fn read_string(input: &str) -> Result<Cow<'_, str>, JsonError> {
    let mut reader = JsonReader::new(input.as_bytes());
    let text = reader.string()?;
    reader.end()?;
    Ok(text)
}

fn read_number(input: &str) -> Result<f64, JsonError> {
    let mut reader = JsonReader::new(input.as_bytes());
    let number = reader.number()?;
    reader.end()?;
    Ok(number)
}

fn is_json(input: &str) -> bool {
    let mut reader = JsonReader::new(input.as_bytes());
    reader.skip().and_then(|()| reader.end()).is_ok()
}

#[test]
fn members_and_elements_come_in_order_around_nested_ones() {
    let mut reader = JsonReader::new(br#" { "a" : [ [ ] , 2 ] , "b" : { } , "c" : true } "#);
    reader.enter_object().unwrap();

    assert_eq!(reader.next_key().unwrap().as_deref(), Some("a"));
    reader.enter_array().unwrap();
    assert!(reader.next_element().unwrap());
    reader.enter_array().unwrap();
    assert!(!reader.next_element().unwrap());
    assert!(reader.next_element().unwrap());
    assert_eq!(reader.number(), Ok(2.0));
    assert!(!reader.next_element().unwrap());

    assert_eq!(reader.next_key().unwrap().as_deref(), Some("b"));
    assert_eq!(reader.kind(), Ok(JsonKind::Object));
    reader.skip().unwrap();

    assert_eq!(reader.next_key().unwrap().as_deref(), Some("c"));
    assert_eq!(reader.bool(), Ok(true));
    assert_eq!(reader.next_key(), Ok(None));
    assert_eq!(reader.end(), Ok(()));
}

#[test]
fn misplaced_separators_and_trailing_text_are_refused() {
    for input in ["[]", "[1,2]", r#"{"a":1,"b":[{}]}"#, " null\n"] {
        assert!(is_json(input), "{input}");
    }

    for input in [
        "",
        "[,1]",
        "[1,]",
        "[1 2]",
        "[[]1]",
        "[1",
        "{\"a\"}",
        "{\"a\":}",
        "{\"a\":1,}",
        "{a:1}",
        "[1}",
        "1 2",
        "nul",
        "truex",
        "\u{feff}1",
    ] {
        assert!(!is_json(input), "{input}");
    }
}

#[test]
fn a_string_is_borrowed_unless_it_holds_an_escape() {
    assert!(matches!(read_string("\"Zoë\""), Ok(Cow::Borrowed("Zoë"))));

    let decoded = read_string(r#""a\"\\\/\b\f\n\r\t\u00eb\ud83d\ude00z""#).unwrap();
    assert_eq!(decoded, "a\"\\/\u{8}\u{c}\n\r\të😀z");
}

#[test]
fn a_string_with_a_bad_escape_or_a_control_character_is_refused() {
    for input in [
        r#""\x""#,
        r#""\u12""#,
        r#""\ud83d""#,
        r#""\ud83dz""#,
        r#""\ud83dA""#,
        r#""\ude00""#,
        "\"\n\"",
        "\"open",
    ] {
        assert_eq!(read_string(input), Err(JsonError), "{input}");
    }

    let not_utf8 = [b'"', 0xff, b'"'];
    assert_eq!(JsonReader::new(&not_utf8).string(), Err(JsonError));
}

#[test]
fn numbers_follow_the_grammar_of_json() {
    assert_eq!(read_number("-0.5e+3"), Ok(-500.0));
    assert_eq!(read_number("0.1"), Ok(0.1));
    assert_eq!(read_number("1e999"), Ok(f64::INFINITY));
    for input in ["01", "+1", ".5", "1.", "1e", "1e+", "-", "NaN", "0x10"] {
        assert_eq!(read_number(input), Err(JsonError), "{input}");
    }
}

#[test]
fn a_whole_number_is_read_only_when_it_fits_and_is_written_as_one() {
    assert_eq!(JsonReader::new(b"4294967295").u32(), Ok(u32::MAX));
    for input in ["4294967296", "-1", "1.0", "1e3", "\"1\"", "null"] {
        let read = JsonReader::new(input.as_bytes()).u32();
        assert_eq!(read, Err(JsonError), "{input}");
    }
}

#[test]
fn nesting_deeper_than_128_is_refused_whether_read_or_skipped() {
    let nested = |depth: usize| "[".repeat(depth) + &"]".repeat(depth);
    assert!(is_json(&nested(128)));
    assert!(!is_json(&nested(129)));

    let deep = nested(129);
    let mut reader = JsonReader::new(deep.as_bytes());
    for _ in 0..128 {
        reader.enter_array().unwrap();
        assert!(reader.next_element().unwrap());
    }

    assert_eq!(reader.enter_array(), Err(JsonError));
}
