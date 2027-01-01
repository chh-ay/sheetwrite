//! `xl/model/item.data`, the part with Excel's own data model ([MS-XLDM]): a small archive with
//! the definitions of its tables and, for each column, a dictionary and the packed rows.

mod backup;
mod column_files;
pub(crate) mod definitions;
mod file_names;
pub(crate) mod known_tables;
pub(crate) mod model_writer;
pub(crate) mod new_model;
mod source_cipher;
mod table_files;
mod table_store;
#[cfg(test)]
mod tests;

use rustc_hash::FxHashMap;
use sheetwrite_document::{PackedColumn, PackedValues, StoredColumnType};

use self::backup::read::Backup;
use self::column_files::dictionary::read_dictionary;
use self::column_files::segments::read_ids;
use self::definitions::{read_definitions, DefinitionFiles, Definitions, LeftOuts};
use self::table_store::read::{read_table_store, ColumnLayout, ValuesPlace};
use self::table_store::UNITS_OF_CURRENCY;
use crate::error::{Error, ModelFault, Result};
use crate::limits::Limits;
use sheetwrite_base::number_conversion::u64_from_usize;

/// Reads a data model part, one table and one column at a time. `B` holds the part's bytes.
#[derive(Debug)]
pub struct ModelReader<B> {
    backup: Backup<B>,
    /// The place of each file in the archive, by its name without folders.
    files: FxHashMap<String, usize>,
    /// The newest description of each table, by the table's id. Excel counts its version up with
    /// each change of the table.
    table_stores: FxHashMap<String, TableStore>,
    budget: Budget,
}

#[derive(Debug, Clone, Copy)]
struct TableStore {
    version: u32,
    file: usize,
}

/// How the columns of one table are stored. Calculated columns aren't among them: the model
/// computes their rows.
#[derive(Debug)]
pub struct TableLayout {
    row_count: u32,
    columns: Vec<ColumnLayout>,
}

/// Counts the rows and values that were read. A few bytes of a file can claim billions of rows, so
/// memory is reserved only for what was counted here.
#[derive(Debug)]
struct Budget {
    limits: Limits,
    bytes_used: u64,
}

impl Budget {
    fn take(&mut self, count: usize, bytes_each: usize) -> Result<()> {
        let bytes = u64_from_usize(count.saturating_mul(bytes_each));
        self.limits.check(bytes, self.bytes_used)?;
        self.bytes_used += bytes;
        Ok(())
    }
}

impl TableLayout {
    #[must_use]
    pub const fn row_count(&self) -> u32 {
        self.row_count
    }

    pub fn columns(&self) -> impl Iterator<Item = (&str, StoredColumnType)> {
        let columns = self.columns.iter();
        columns.map(|column| (column.name.as_str(), column.column_type))
    }
}

impl<B: AsRef<[u8]>> ModelReader<B> {
    /// Reads only which files the part has.
    pub fn open(part: B, limits: &Limits) -> Result<Self> {
        let backup = Backup::open(part)?;
        let mut files = FxHashMap::default();
        let mut table_stores = FxHashMap::default();
        for (file, path) in backup.paths().enumerate() {
            let name = path.rsplit('\\').next().unwrap_or(path);
            files.insert(name.to_owned(), file);

            let Some((table, version)) = split_table_store(name) else {
                continue;
            };
            let found = TableStore { version, file };
            let newest = table_stores.entry(table.to_owned()).or_insert(found);
            if version > newest.version {
                *newest = found;
            }
        }

        Ok(Self {
            backup,
            files,
            table_stores,
            budget: Budget {
                limits: *limits,
                bytes_used: 0,
            },
        })
    }

    /// Whether Sheetwrite wrote the model and Excel hasn't loaded it since, so that it holds nothing
    /// that a new one would lose.
    pub const fn is_from_sheetwrite(&self) -> bool {
        self.backup.is_from_sheetwrite
    }

    /// `table` is Excel's id of it.
    pub fn table(&self, table: &str) -> Result<TableLayout> {
        let store = self.table_stores.get(table).ok_or_else(|| missing(table))?;
        let xml = self.backup.unpack(store.file, &self.budget.limits)?;
        read_table_store(&xml, table)
    }

    /// All rows read so far count towards the limit until this is called.
    pub const fn forget_used_bytes(&mut self) {
        self.budget.bytes_used = 0;
    }

    /// Reads all rows of `table` and drops them, to know now whether they can be read.
    pub fn check_rows(&mut self, table: &TableLayout) -> Result<()> {
        for index in 0..table.columns.len() {
            self.column(table, index)?;
        }
        Ok(())
    }

    /// Reads the rows of the column at `index` of [`TableLayout::columns`].
    pub fn column(&mut self, table: &TableLayout, index: usize) -> Result<PackedColumn> {
        let layout = table.columns.get(index).ok_or(ModelFault::MissingFile)?;
        self.packed_column(layout)
            .map_err(|error| error.about(layout.name.clone()))
    }

    fn packed_column(&mut self, layout: &ColumnLayout) -> Result<PackedColumn> {
        let ids = read_ids(
            &self.unpack(&layout.rows_file)?,
            &layout.segments,
            &mut self.budget,
        )?;
        let mut values = match &layout.values {
            ValuesPlace::Dictionary(file) => {
                read_dictionary(&self.unpack(file)?, &mut self.budget)?
            }
            ValuesPlace::Scale { base, magnitude } => PackedValues::Scaled {
                base: *base,
                magnitude: *magnitude,
            },
            ValuesPlace::Nowhere => PackedValues::Numbers(Box::default()),
        };
        if layout.column_type == StoredColumnType::Currency {
            values = match values {
                PackedValues::Numbers(units) => {
                    let numbers = units.iter().map(|number| number / UNITS_OF_CURRENCY);
                    PackedValues::Numbers(numbers.collect())
                }
                PackedValues::Scaled { base, magnitude } => PackedValues::Scaled {
                    base,
                    magnitude: magnitude * UNITS_OF_CURRENCY,
                },
                texts @ PackedValues::Texts(_) => texts,
            };
        }
        PackedColumn::new(layout.column_type, ids, values)
            .ok_or_else(|| ModelFault::Dictionary.into())
    }

    /// Reads what the model has besides the rows of its tables.
    pub fn definitions(&self) -> Result<(Definitions, LeftOuts)> {
        let mut files = DefinitionFiles::default();
        for (index, path) in self.backup.paths().enumerate() {
            let list = if path.ends_with(file_names::TABLE) {
                &mut files.tables
            } else if path.ends_with(file_names::MEASURE_GROUP) {
                &mut files.measure_groups
            } else if path.ends_with(file_names::CUBE) {
                &mut files.cubes
            } else if path.ends_with(file_names::SCRIPT) {
                &mut files.scripts
            } else {
                continue;
            };
            list.push(self.file(index)?);
        }

        read_definitions(&files)
    }

    fn unpack(&self, name: &str) -> Result<Vec<u8>> {
        let file = self.files.get(name).ok_or_else(|| missing(name))?;
        self.backup.unpack(*file, &self.budget.limits)
    }

    /// The path of each file, relative to a folder of the machine that wrote it, with `\\` between
    /// the folders.
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.backup.paths()
    }

    /// The file at `index` of [`Self::paths`].
    pub fn file(&self, index: usize) -> Result<Vec<u8>> {
        self.backup.unpack(index, &self.budget.limits)
    }
}

/// The table and the version in `Sales.3.tbl.xml`. The files of hierarchies and relationships have
/// a `$` in their names.
fn split_table_store(name: &str) -> Option<(&str, u32)> {
    let name_and_version = name.strip_suffix(file_names::TABLE_STORE)?;
    let (table, digits) = name_and_version.rsplit_once('.')?;
    let version = digits.parse().ok()?;
    (!table.contains('$')).then_some((table, version))
}

#[cold]
fn missing(name: &str) -> Error {
    Error::from(ModelFault::MissingFile).about(name.to_owned())
}

/// Half of a pair of units becomes U+FFFD.
fn text_from_utf16(units: impl Iterator<Item = [u8; 2]>) -> String {
    char::decode_utf16(units.map(u16::from_le_bytes))
        .map(|character| character.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}
