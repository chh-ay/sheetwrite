//! What the files of a model are called: the object's name, its version and one of these ends. An
//! object with files of its own has a folder of the same name without `.xml`.

pub(super) const TABLE: &str = ".dim.xml";
pub(super) const TABLE_STORE: &str = ".tbl.xml";
pub(super) const CUBE: &str = ".cub.xml";
pub(super) const MEASURE_GROUP: &str = ".det.xml";
pub(super) const PARTITION: &str = ".prt.xml";
pub(super) const SCRIPT: &str = ".scr.xml";
pub(super) const DATA_SOURCE: &str = ".ds.xml";
pub(super) const KEY: &str = "CryptKey.bin";

/// The script of a new model.
pub(super) fn new_script() -> String {
    format!("MdxScript.0{SCRIPT}")
}

/// The partition of a table in a new model.
pub(super) fn new_partition(table: &str) -> String {
    format!("{table}.1{PARTITION}")
}
