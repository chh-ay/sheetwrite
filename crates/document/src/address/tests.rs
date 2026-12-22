use super::{A1Reference, AddressError};

#[test]
fn an_address_reads_as_people_write_it_and_is_written_as_excel_does() {
    for (text, written) in [
        ("Data!B2:C5", "Data!B2:C5"),
        ("data!$c$5:b2", "data!B2:C5"),
        ("'My sheet'!A:A", "'My sheet'!A:A"),
        ("'Data'!1:3", "Data!1:3"),
        ("'It''s'!B2", "'It''s'!B2"),
        ("'a,b!c'!B2", "'a,b!c'!B2"),
        ("Größe!B2", "'Größe'!B2"),
        ("2024!B2", "'2024'!B2"),
        ("A1:B2,D4", "A1:B2,D4"),
        (" Data!A1 , D4 : E5 ", "Data!A1,D4:E5"),
        ("Data!A1,data!D4", "Data!A1,D4"),
        ("'a''b'!A1,'A''B'!D4", "'a''b'!A1,D4"),
    ] {
        let reference = A1Reference::read(text).unwrap();
        assert_eq!(reference.to_string(), written, "{text}");
        assert_eq!(A1Reference::read(written).unwrap(), reference, "{text}");
    }
}

#[test]
fn a_text_that_is_no_address_says_which_part_is_wrong() {
    let part = str::to_owned;
    for (text, error) in [
        ("", AddressError::Empty),
        ("  ", AddressError::Empty),
        ("Data!", AddressError::NoCells(part(""))),
        ("A1,", AddressError::NoCells(part(""))),
        ("Total", AddressError::NoCells(part("Total"))),
        ("Tax", AddressError::LoneLine(part("Tax"))),
        ("A1:B2:C3", AddressError::NoCells(part("B2:C3"))),
        ("A1;B2", AddressError::NoCells(part("A1;B2"))),
        ("Data!B", AddressError::LoneLine(part("B"))),
        ("$3", AddressError::LoneLine(part("$3"))),
        ("A:1", AddressError::MixedEnds(part("A:1"))),
        ("B2:C", AddressError::MixedEnds(part("B2:C"))),
        ("A0", AddressError::OutsideSheet(part("A0"))),
        ("Data!XFE1", AddressError::OutsideSheet(part("XFE1"))),
        ("A1:A1048577", AddressError::OutsideSheet(part("A1048577"))),
        (
            "My sheet!A1",
            AddressError::UnquotedSheetName(part("My sheet")),
        ),
        ("'My sheet!A1", AddressError::OpenQuote),
        ("'My sheet'A1", AddressError::OpenQuote),
        ("'It's'!A1", AddressError::OpenQuote),
        ("!A1", AddressError::SheetName(part(""))),
        ("a/b!A1", AddressError::SheetName(part("a/b"))),
        ("=Data!A1", AddressError::Formula),
        ("#REF!", AddressError::DeletedCells),
        ("Data!#REF!", AddressError::DeletedCells),
        ("A1,#ref!", AddressError::DeletedCells),
        ("A1:#REF!", AddressError::DeletedCells),
        ("Data!A1:#REF!", AddressError::DeletedCells),
        ("Data!#REF!:B2", AddressError::DeletedCells),
        ("[Book.xlsx]Data!A1", AddressError::OtherWorkbook),
        ("'C:\\[Book.xlsx]Data'!A1", AddressError::OtherWorkbook),
        ("Jan:Mar!A1", AddressError::SeveralSheets),
        ("'Jan:My Mar'!A1", AddressError::SeveralSheets),
        ("Data!A1,Costs!B2", AddressError::SeveralSheets),
        ("A1,Costs!B2", AddressError::SeveralSheets),
    ] {
        assert_eq!(A1Reference::read(text), Err(error), "{text}");
    }

    let long = "A1,".repeat(3_000);
    assert_eq!(A1Reference::read(&long), Err(AddressError::TooLong));
}

#[test]
fn a_hint_for_an_unquoted_name_can_be_copied() {
    let error = A1Reference::read("Bob's data!A1").unwrap_err();
    assert_eq!(error.hint(), "Write 'Bob''s data'! before the cells.");
}
