use super::{ChangedFields, EntryChange, EntryKeys, FieldChange};

#[test]
fn fields_that_change_together_go_whole_also_when_one_is_a_list_by_key() {
    let entry = || FieldChange::Entries(EntryKeys(vec![(r#""a""#.to_owned(), EntryChange::Adds)]));
    let names = ["areas", "list", "text"];
    let together = ["areas", "list"];

    for (changes, expected) in [
        (
            [FieldChange::Nothing, entry(), FieldChange::Nothing],
            [FieldChange::Whole, FieldChange::Whole, FieldChange::Nothing],
        ),
        (
            [FieldChange::Nothing, FieldChange::Nothing, entry()],
            [FieldChange::Nothing, FieldChange::Nothing, entry()],
        ),
    ] {
        let after = ChangedFields::new(changes.to_vec()).with_dependent(&together, &names);
        assert_eq!(after, ChangedFields::new(expected.to_vec()));
    }
}
