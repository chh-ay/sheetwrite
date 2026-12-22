//! The crate through its public interface. The record rules are Excel 16.0's,
//! recorded from `Csv.Document` and from opening the same text as a file.

use super::*;

const LIMITS: Limits = Limits {
    rows_max: 1_000,
    columns_max: 100,
    field_bytes_max: 10_000,
};
const FOUND: ReadOptions = ReadOptions {
    encoding: None,
    delimiter: None,
    separator_line: SeparatorLine::Instruction,
    quoted_break: QuotedBreak::Text,
    limits: LIMITS,
};
const COMMA: ReadOptions = ReadOptions {
    delimiter: Some(b','),
    ..FOUND
};

/// A file as read: each record's fields, quoted ones in `«»`.
#[derive(Debug, Default, PartialEq)]
struct File {
    dialect: Option<Dialect>,
    records: Vec<Vec<String>>,
    current: Vec<String>,
}

impl RecordSink for File {
    type Refusal = ();

    fn field(&mut self, field: Field<'_>) -> Result<(), ()> {
        self.current.push(if field.is_quoted {
            format!("«{}»", field.text)
        } else {
            field.text.to_owned()
        });
        Ok(())
    }

    fn end_record(&mut self) -> Result<(), ()> {
        self.records.push(std::mem::take(&mut self.current));
        Ok(())
    }
}

impl FileSink for File {
    fn start(&mut self, sample: &Sample<'_>) -> Result<(), ()> {
        assert!(self.dialect.replace(sample.dialect).is_none());
        Ok(())
    }
}

type FoundEncoding = (Encoding, EncodingSource);
/// The bytes, the encoding asked for, the one found and the record's fields.
type EncodingCase<'a> = (&'a [u8], Option<Encoding>, FoundEncoding, &'a str);
type Read = (File, FoundEncoding, Problems);
type ReadOutcome = Result<Read, ReadError<()>>;

fn read_chunks<'a>(
    chunks: impl IntoIterator<Item = &'a [u8]>,
    options: ReadOptions,
) -> ReadOutcome {
    let mut reader = Reader::new(options);
    let mut file = File::default();
    for chunk in chunks {
        reader.push(chunk, &mut file)?;
    }
    reader.finish(&mut file)?;
    let problems = reader.problems().cloned().unwrap_or_default();
    Ok((file, reader.encoding(), problems))
}

fn read(bytes: &[u8], options: ReadOptions) -> Read {
    read_chunks([bytes], options).unwrap()
}

fn records(text: &str, options: ReadOptions) -> String {
    let (file, _, _) = read(text.as_bytes(), options);
    file.records
        .iter()
        .map(|record| record.join("|"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn records_and_quotes_read_as_in_excel() {
    let cases = [
        ("a,b\r\n1,2\r\n", "a|b\n1|2"),
        ("a,b\n1,2", "a|b\n1|2"),
        ("a,b\r1,2\r", "a|b\n1|2"),
        ("a\r\nb\nc\rd\n\re", "a\nb\nc\nd\n\ne"),
        ("1,2\n\n3,4", "1|2\n\n3|4"),
        ("\n1,2\n\n\n", "\n1|2\n\n"),
        ("1,,\n,", "1||\n|"),
        ("\"a,b\",2", "«a,b»|2"),
        ("\"a\"\"b\",2", "«a\"b»|2"),
        ("\"a\r\nb\",2\n3,4", "«a\r\nb»|2\n3|4"),
        ("\"\",\n\"\"", "«»|\n«»"),
        ("\"ab\"cd,2\n3,4", "«abcd»|2\n3|4"),
        ("\"ab\" ,2", "«ab »|2"),
        ("\"ab\"cd\",2\",3", "«abcd\"»|2\"|3"),
        ("1,\"ab\n3,4", "1|«ab\n3,4»"),
        ("1,\"", "1|«»"),
        ("a\"b,c\"d,3", "a\"b|c\"d|3"),
        ("1, \"a,b\",3", "1| \"a|b\"|3"),
    ];
    for (text, expected) in cases {
        assert_eq!(records(text, COMMA), expected, "{text:?}");
    }
}

#[test]
fn a_line_break_ends_a_quoted_record_where_asked() {
    let lines = ReadOptions {
        quoted_break: QuotedBreak::RecordEnd,
        ..COMMA
    };
    assert_eq!(
        records("\"a\nb\",2\n\"a,b\",3\n1,\"ab\n3", lines),
        "«a»\nb\"|2\n«a,b»|3\n1|«ab»\n3"
    );
}

#[test]
fn the_delimiter_is_found_with_how_sure_it_is() {
    use DelimiterSource::{Consistent, Guessed, NoneFound, SeparatorLine};

    let cases = [
        ("a,b\n1,2", b',', Consistent),
        ("a;b\n1,5;2", b';', Consistent),
        ("1,5;2,5\n3,5;1,0", b';', Guessed),
        ("a\tb,c\n1\t2", b'\t', Consistent),
        ("a|b\n1|2", b'|', Consistent),
        ("report\na,b\n1,2", b',', Guessed),
        ("\"a;b;c\",d\n\"e;f\",g", b',', Consistent),
        ("a\nb", b',', NoneFound),
        ("", b',', NoneFound),
        ("sep=;\r\n1,5;2,5", b';', SeparatorLine),
        ("SEP=x\n1x2", b'x', SeparatorLine),
    ];
    for (text, delimiter, source) in cases {
        let (file, _, _) = read(text.as_bytes(), FOUND);
        let dialect = file.dialect.unwrap();
        assert_eq!(
            (dialect.delimiter, dialect.delimiter_source),
            (delimiter, source),
            "{text:?}"
        );
    }
    assert_eq!(records("sep=;\r\na;b,c", COMMA), "a;b|c");
    let as_record = ReadOptions {
        separator_line: super::SeparatorLine::Record,
        ..FOUND
    };
    assert_eq!(records("sep=;\n1;2", as_record), "sep=|\n1|2");
}

fn utf16(text: &str, bytes_of: impl Fn(u16) -> [u8; 2]) -> Vec<u8> {
    text.encode_utf16().flat_map(bytes_of).collect()
}

#[test]
fn encodings_are_found_from_a_mark_or_the_bytes() {
    use Encoding::{Utf16BigEndian, Utf16LittleEndian, Utf8, Windows1252};
    use EncodingSource::{ByteOrderMark, Bytes, Given, Guessed};

    let little = utf16("\u{FEFF}ab,é😀", u16::to_le_bytes);
    let big = utf16("\u{FEFF}ab,é😀", u16::to_be_bytes);
    let cases: [EncodingCase<'_>; 10] = [
        ("ab,é😀".as_bytes(), None, (Utf8, Bytes), "ab|é😀"),
        (
            "\u{FEFF}ab,é😀".as_bytes(),
            None,
            (Utf8, ByteOrderMark),
            "ab|é😀",
        ),
        (&little, None, (Utf16LittleEndian, ByteOrderMark), "ab|é😀"),
        (&big, None, (Utf16BigEndian, ByteOrderMark), "ab|é😀"),
        (&little[2..], None, (Utf16LittleEndian, Bytes), "ab|é😀"),
        (&big[2..], None, (Utf16BigEndian, Bytes), "ab|é😀"),
        (b"ab,\xE9\x80", None, (Windows1252, Guessed), "ab|é€"),
        (b"ab,\xE9", None, (Windows1252, Guessed), "ab|é"),
        (
            "ab,é".as_bytes(),
            Some(Windows1252),
            (Windows1252, Given),
            "ab|Ã©",
        ),
        (
            &little,
            Some(Windows1252),
            (Utf16LittleEndian, ByteOrderMark),
            "ab|é😀",
        ),
    ];
    for (bytes, encoding, found, expected) in cases {
        let options = ReadOptions { encoding, ..COMMA };
        let (file, read_as, _) = read(bytes, options);
        assert_eq!(
            (read_as, file.records[0].join("|").as_str()),
            (found, expected),
            "{bytes:?}"
        );
    }
}

/// The records before the first character past ASCII are ASCII, which both
/// encodings write alike, so they were right whichever one is found later.
#[test]
fn the_first_character_past_ascii_decides_however_late_it_comes() {
    let options = ReadOptions {
        limits: Limits {
            rows_max: 1_048_576,
            ..LIMITS
        },
        ..FOUND
    };
    let line = b"12345,plain text\n";
    let mut bytes = line.repeat(10_000_000_usize.div_ceil(line.len()));
    let rows = bytes.len().div_euclid(line.len());
    bytes.extend_from_slice(b"1,\xE9t\xE9\n");
    let (file, encoding, problems) = read_chunks(bytes.chunks(65_536), options).unwrap();

    assert_eq!(encoding, (Encoding::Windows1252, EncodingSource::Guessed));
    assert_eq!(file.records[rows - 1], ["12345", "plain text"]);
    assert_eq!(file.records[rows], ["1", "été"]);
    assert_eq!(problems, Problems::default());
}

#[test]
fn problems_name_the_record_and_the_field() {
    let place = |row, column| Place { row, column };
    let (file, _, problems) = read(b"\xC3\xA9,b\n1,\"x\"y,\n\n\xFF,\xE2\x82\n1,\"open\n", COMMA);

    assert_eq!(file.records[3], ["\u{FFFD}", "\u{FFFD}"]);
    let expected = [
        (
            ProblemKind::InvalidCharacter,
            vec![place(3, 0), place(3, 1)],
        ),
        (ProblemKind::TextAfterQuote, vec![place(1, 1)]),
        (ProblemKind::UnclosedQuote, vec![place(4, 1)]),
        (ProblemKind::UnevenRow, vec![place(1, 0)]),
    ];
    for (kind, places) in expected {
        let found = problems.of(kind);
        assert_eq!(
            (found.count, &found.places),
            (places.len(), &places),
            "{kind:?}"
        );
    }
}

#[test]
fn limits_stop_a_file_at_the_field_that_passes_them() {
    let limits = Limits {
        rows_max: 2,
        columns_max: 2,
        field_bytes_max: 3,
    };
    let stop = |text: &str| {
        let options = ReadOptions { limits, ..COMMA };
        match read_chunks([text.as_bytes()], options) {
            Err(ReadError::TooLarge { limit, place }) => Some((limit, place.row, place.column)),
            Err(ReadError::Refused(())) | Ok(_) => None,
        }
    };
    assert_eq!(stop("abc,b\n1,2\n"), None);
    assert_eq!(stop("1\n2\n3"), Some((Limit::Rows, 2, 0)));
    assert_eq!(stop("1\n1,2,3"), Some((Limit::Columns, 1, 2)));
    let field = |is_quoted| Limit::FieldBytes { is_quoted };
    assert_eq!(stop("1,abcd"), Some((field(false), 0, 1)));
    assert_eq!(stop("1,\"ab\n1,2"), Some((field(true), 0, 1)));
}

/// A small linear congruential generator, so a failure repeats.
struct Random(u64);

impl Random {
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(1);
        usize::try_from(self.0 >> 33).unwrap() % bound
    }

    fn pick<'a, T: ?Sized>(&mut self, from: &[&'a T]) -> &'a T {
        from[self.below(from.len())]
    }
}

const PIECES: [&[u8]; 22] = [
    b",",
    b",",
    b";",
    b"\t",
    b"\"",
    b"\"",
    b"\"\"",
    b"\r\n",
    b"\n",
    b"\r",
    b"a",
    b"12.5",
    b" ",
    b"\xC3\xA9",
    b"\xF0\x9F\x98\x80",
    b"\xE9",
    b"\xF0\x9F",
    b"\xFF\xFE",
    b"\xEF\xBB\xBF",
    b"\0",
    b"\xD8",
    b"sep=;",
];

#[test]
fn any_split_of_any_bytes_reads_the_same() {
    let mut random = Random(7);
    for _ in 0..4_000 {
        let pieces = 1 + random.below(24);
        let bytes: Vec<u8> = (0..pieces)
            .flat_map(|_| random.pick(&PIECES).iter().copied())
            .collect();
        let whole = read(&bytes, FOUND);
        assert_eq!(
            read_chunks(bytes.chunks(1), FOUND).unwrap(),
            whole,
            "byte by byte: {bytes:?}"
        );
        let split = random.below(bytes.len());
        assert_eq!(
            read_chunks([&bytes[..split], &bytes[split..]], FOUND).unwrap(),
            whole,
            "at {split}: {bytes:?}"
        );
    }
}

#[test]
fn a_file_longer_than_the_sample_reads_the_same_in_any_chunks() {
    let options = ReadOptions {
        limits: Limits {
            rows_max: 100_000,
            ..LIMITS
        },
        ..FOUND
    };
    let text: String = (0..60_000)
        .map(|row| format!("{row};\"é\"\"{row}\";😀\r\n"))
        .collect();
    let whole = read(text.as_bytes(), options);
    assert_eq!(whole.0.records.len(), 60_000);
    assert_eq!(whole.0.records[59_999], ["59999", "«é\"59999»", "😀"]);
    for size in [1, 4_093, 65_536, 262_143] {
        let chunks = text.as_bytes().chunks(size);
        assert_eq!(
            read_chunks(chunks, options).unwrap(),
            whole,
            "chunks of {size}"
        );
    }
}

fn write_record(writer: &mut Writer, record: &[&str]) {
    for field in record {
        writer.field(field, Quotes::Always);
    }
    writer.end_record();
}

#[test]
fn written_records_read_back() {
    let texts = [
        "",
        "a",
        " a ",
        "a,b",
        "a;b",
        "a\tb",
        "say \"hi\"",
        "\"",
        "a\nb",
        "a\r\nb",
        "\r",
        "é",
        "😀",
        "\u{FEFF}x",
        "sep=;",
        "1.5",
    ];
    let mut random = Random(11);
    let written: Vec<Vec<&str>> = (0..200)
        .map(|_| (0..3).map(|_| random.pick(&texts)).collect())
        .collect();
    let expected: Vec<Vec<String>> = written
        .iter()
        .map(|record| record.iter().map(|text| format!("«{text}»")).collect())
        .collect();
    let encodings = [
        Encoding::Utf8,
        Encoding::Utf16LittleEndian,
        Encoding::Utf16BigEndian,
    ];
    for (encoding, delimiter) in encodings
        .into_iter()
        .flat_map(|encoding| b",;\t|".map(|delimiter| (encoding, delimiter)))
    {
        let mut writer = Writer::new(WriteOptions {
            delimiter,
            line_end: LineEnd::CarriageReturnLineFeed,
            encoding,
            mark: ByteOrderMark::Written,
        });
        for record in &written {
            write_record(&mut writer, record);
        }
        let options = ReadOptions {
            delimiter: Some(delimiter),
            ..FOUND
        };
        let (file, _, _) = read(&writer.take(), options);
        assert_eq!(file.records, expected);
    }
}

#[test]
fn a_field_is_quoted_only_where_needed() {
    let mut writer = Writer::new(WriteOptions {
        delimiter: b';',
        line_end: LineEnd::LineFeed,
        encoding: Encoding::Windows1252,
        mark: ByteOrderMark::Written,
    });
    for field in ["sep=;", "a,b", "a;b", "a\"b", " é ", "€日"] {
        writer.field(field, Quotes::WhereNeeded);
    }
    writer.end_record();
    writer.field("sep=;x", Quotes::Always);
    writer.blank();
    writer.field("a\rb", Quotes::WhereNeeded);
    writer.end_record();

    assert_eq!(
        writer.take(),
        b"\"sep=;\";a,b;\"a;b\";\"a\"\"b\"; \xE9 ;\x80?\n\"sep=;x\";;\"a\rb\"\n"
    );
    let lost = writer.missing_characters();
    assert_eq!(
        (lost.count, lost.places[0]),
        (1, Place { row: 0, column: 5 })
    );
}
