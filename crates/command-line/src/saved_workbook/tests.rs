use std::fs;
use std::io::{self, Write};

use super::make_new_file;

#[test]
fn a_file_that_cannot_be_filled_is_not_left_there() {
    let name = format!("sheetwrite-{}-half.xlsx", std::process::id());
    let path = std::env::temp_dir().join(name);

    let made = make_new_file(&path, |file| {
        file.write_all(b"half")?;
        Err(io::ErrorKind::StorageFull.into())
    });

    assert_eq!(made.unwrap_err().kind(), io::ErrorKind::StorageFull);
    assert!(!fs::exists(&path).unwrap());
}
