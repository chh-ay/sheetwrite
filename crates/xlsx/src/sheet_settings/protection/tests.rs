use std::io::Cursor;

use sheetwrite_document::{
    to_json, PasswordCheck, PasswordCheckFault, ProblemCode, SheetProtection,
};

use crate::workbook_tests::{write_workbook, Spelled, ONE_SHEET};
use crate::{Limits, WorkbookReader};

/// The protection of a sheet with these attributes, and the codes of what is reported.
fn read(attributes: &str) -> (Option<SheetProtection>, Vec<ProblemCode>) {
    let sheet = format!("<sheetData/><sheetProtection {attributes}/>");
    let file = write_workbook(ONE_SHEET, "", &sheet);
    let mut workbook = WorkbookReader::open(Cursor::new(file), &Limits::default()).unwrap();
    let mut reader = workbook.sheet(0).unwrap().unwrap();
    while reader.next_block(&mut Spelled).unwrap().is_some() {}
    let codes = reader.problems().iter().map(|problem| problem.code);
    (reader.protection().cloned(), codes.collect())
}

#[test]
fn reads_what_a_protected_sheet_allows() {
    let (protection, codes) = read("sheet=\"1\" password=\"CC1A\" objects=\"1\" sort=\"0\"");
    let json = to_json(&protection.unwrap());
    assert!(
        json.contains(r#""password":{"legacyHash":52250}"#)
            && json.contains(r#""allowsSorting":true"#)
            && !json.contains("allowsEditingObjects"),
        "{json}"
    );
    assert_eq!(codes, []);

    assert_eq!(read("sheet=\"0\" password=\"CC1A\"").0, None);
    assert_eq!(read("sheet=\"1\"").0.unwrap().password, None);
    for unprotected in ["", "sheet=\"false\"", "sheet=\" 0 \""] {
        assert_eq!(read(unprotected).0, None, "{unprotected}");
    }
}

#[test]
fn a_damaged_flag_opens_nothing() {
    let strict = to_json(&read("sheet=\"1\" objects=\"1\"").0.unwrap());
    for damaged in [
        "sheet=\"yes\" objects=\"1\"",
        "sheet=\"\" objects=\"1\"",
        "sheet=\"true\" objects=\"on\"",
        "sheet=\"1\" objects=\"1\" sort=\"no\"",
    ] {
        let protection = read(damaged).0.unwrap();
        assert_eq!(to_json(&protection), strict, "{damaged}");
    }
}

/// Each pair is two elements, and what they refuse together.
#[test]
fn of_two_protections_the_stricter_one_counts() {
    for (written, together) in [
        ("sheet=\"1\"/><sheetProtection sheet=\"0\"", "sheet=\"1\""),
        ("sheet=\"0\"/><sheetProtection sheet=\"1\"", "sheet=\"1\""),
        ("sheet=\"1\"/><sheetProtection", "sheet=\"1\""),
        (
            "sheet=\"1\" sort=\"0\" autoFilter=\"0\"/>\
             <sheetProtection sheet=\"1\" sort=\"0\" objects=\"1\" selectLockedCells=\"1\"",
            "sheet=\"1\" sort=\"0\" objects=\"1\" selectLockedCells=\"1\"",
        ),
        (
            "sheet=\"1\"/><sheetProtection sheet=\"1\" password=\"CC1A\"",
            "sheet=\"1\" password=\"CC1A\"",
        ),
        (
            "sheet=\"1\" password=\"CC1A\"/><sheetProtection sheet=\"1\" password=\"CBEB\"",
            "sheet=\"1\" password=\"CC1A\"",
        ),
    ] {
        let expected = read(together).0.unwrap();
        assert_eq!(read(written).0, Some(expected), "{written}");
    }
}

#[test]
fn a_damaged_password_keeps_the_sheet_locked() {
    let algorithm = "sheet=\"1\" algorithmName=\"SHA-512\"";
    for (attributes, kept) in [
        (
            "hashValue=\"not base64!\" saltValue=\"c2FsdA==\" spinCount=\"100000\"",
            r#""salt":"c2FsdA==","hash":"not base64!","roundCount":"100000""#,
        ),
        (
            "hashValue=\"aGFzaA==\" spinCount=\"100000\"",
            r#""hash":"aGFzaA==","roundCount":"100000""#,
        ),
        (
            "hashValue=\"\" saltValue=\"c2FsdA==\" spinCount=\"1\"",
            r#""salt":"c2FsdA==","roundCount":"1""#,
        ),
        // The old hash beside it doesn't open the sheet either.
        (
            "saltValue=\"c2FsdA==\" password=\"CC1A\"",
            r#""salt":"c2FsdA==","legacyHash":"CC1A""#,
        ),
    ] {
        let (protection, codes) = read(&format!("{algorithm} {attributes}"));
        let password = protection.unwrap().password.unwrap();
        assert_eq!(
            to_json(&password),
            format!(r#"{{"damaged":{{"algorithm":"SHA-512",{kept}}}}}"#)
        );
        assert_eq!(
            password.attempt("").err(),
            Some(PasswordCheckFault::Damaged),
            "{attributes}"
        );
        assert_eq!(codes, [ProblemCode::DamagedPassword], "{attributes}");
    }

    for old in ["", "+CBE", "CBEBE"] {
        let (protection, codes) = read(&format!("sheet=\"1\" password=\"{old}\""));
        let password = protection.unwrap().password;
        assert!(matches!(password, Some(PasswordCheck::Damaged(_))), "{old}");
        assert_eq!(codes, [ProblemCode::DamagedPassword], "{old}");
    }
}

#[test]
fn an_unknown_method_is_not_called_damaged() {
    let rest = "hashValue=\"aGFzaA==\" saltValue=\"c2FsdA==\" spinCount=\"1\"";
    let long = format!("algorithmName=\"{}\" {rest}", "x".repeat(33));
    for attributes in [
        "algorithmName=\"MD5\" hashValue=\"aGFzaA==\" spinCount=\"1\"",
        &format!("algorithmName=\"My own\" {rest}"),
        &long,
    ] {
        let (protection, codes) = read(&format!("sheet=\"1\" {attributes}"));
        let fault = protection.unwrap().password.unwrap().attempt("").err();
        let unsupported = Some(PasswordCheckFault::UnsupportedAlgorithm);
        assert_eq!((fault, codes), (unsupported, vec![]), "{attributes}");
    }
}

#[test]
fn a_file_can_ask_for_no_rounds() {
    let (protection, codes) = read(
        "sheet=\"1\" algorithmName=\"SHA-512\" hashValue=\"aGFzaA==\" saltValue=\"c2FsdA==\" spinCount=\"0\"",
    );
    let password = protection.unwrap().password;
    assert!(matches!(password, Some(PasswordCheck::Hash(_))));
    assert_eq!(codes, []);
}
