use super::{Problem, ProblemCode, ProblemSeverity};
use crate::address::A1Reference;
use crate::record::{from_json, to_json};

#[test]
fn a_problem_is_written_without_what_it_lacks_and_reads_back() {
    let location = A1Reference::read("'My sheet'!B2:B9").unwrap();
    let problem = Problem::new(ProblemCode::CellError, "3 formulas show #N/A.")
        .at(location)
        .in_places(3);

    let written = to_json(&problem);

    assert_eq!(
        written,
        "{\"code\":\"cell-error\",\"severity\":\"error\",\"location\":\"'My sheet'!B2:B9\",\
         \"count\":3,\"message\":\"3 formulas show #N/A.\",\
         \"hint\":\"Correct the formula or a cell it reads.\"}"
    );
    assert_eq!(from_json(&written), Ok(problem));
}

#[test]
fn a_location_that_is_no_address_is_refused() {
    let text =
        r#"{"code":"no-saved-result","severity":"info","location":"B0","message":"","hint":""}"#;

    assert!(from_json::<Problem>(text).is_err());
    assert_eq!(ProblemCode::NoSavedResult.severity(), ProblemSeverity::Info);
}
