//! `xl/model/item.data`, the part with Excel's own data model ([MS-XLDM]): a small archive with
//! the definitions of its tables and, for each column, a dictionary and the packed rows.

mod backup;
mod column_files;
pub(crate) mod definitions;
mod file_names;
pub(crate) mod model_writer;
pub(crate) mod new_model;
mod source_cipher;
mod table_files;
pub(crate) mod table_sources;
mod table_store;
#[cfg(test)]
mod tests;

use rustc_hash::FxHashMap;
use sheetwrite_document::{PackedColumn, PackedValues, StoredColumnType};

use self::backup::change::Change;
use self::backup::read::Backup;
use self::column_files::dictionary::read_dictionary;
use self::column_files::segments::read_ids;
use self::definitions::script::change::change_script;
use self::definitions::{
    column_names, read_definitions, DefinitionFiles, FormulaDefinition, ReadDefinitions,
};
use self::model_writer::BuiltModel;
use self::new_model::PivotMeasure;
use self::table_store::read::{read_table_store, ColumnLayout, ValuesPlace};
use crate::error::{Error, ModelFault, Result};
use crate::limits::Limits;
use sheetwrite_base::number_conversion::{u64_from_usize, usize_from_u32};

/// Reads a data model part, one table and one column at a time. `B` holds the part's bytes.
#[derive(Debug)]
pub struct ModelReader<B> {
    backup: Backup<B>,
    /// The place of each file in the archive, by its name without folders.
    files: FxHashMap<String, usize>,
    /// How each table is stored, by the table's id.
    table_stores: NewestFiles,
    /// What defines each table, by the table's id.
    tables: NewestFiles,
    budget: Budget,
}

/// Excel counts the version of a file up with each change of its table. Here is the newest version
/// of each, with its place in the archive.
type NewestFiles = FxHashMap<String, (u32, usize)>;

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

    /// By the ids of the columns.
    fn set_names(&mut self, mut names: FxHashMap<String, String>) {
        for column in &mut self.columns {
            if let Some(name) = names.remove(&column.id) {
                column.name = name;
            }
        }
    }

    /// An older version saved Excel's id of a column instead of its name.
    #[must_use]
    pub fn place_of(&self, column: &str) -> Option<usize> {
        let place = self.columns.iter().position(|one| one.name == column);
        place.or_else(|| self.columns.iter().position(|one| one.id == column))
    }
}

impl<B: AsRef<[u8]>> ModelReader<B> {
    /// Reads only which files the part has.
    pub fn open(part: B, limits: &Limits) -> Result<Self> {
        let backup = Backup::open(part)?;
        let mut files = FxHashMap::default();
        let mut table_stores = NewestFiles::default();
        let mut tables = NewestFiles::default();
        for (file, path) in backup.paths().enumerate() {
            let name = path.rsplit('\\').next().unwrap_or(path);
            files.insert(name.to_owned(), file);

            note_newest(&mut table_stores, (name, file), file_names::TABLE_STORE);
            note_newest(&mut tables, (name, file), file_names::TABLE);
        }

        Ok(Self {
            backup,
            files,
            table_stores,
            tables,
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
        let (_, store) = self.table_stores.get(table).ok_or_else(|| missing(table))?;
        let xml = self.backup.unpack(*store, &self.budget.limits, 0)?;
        let mut layout = read_table_store(&xml, table)?;
        if let Some((_, definition)) = self.tables.get(table) {
            let defined = self.backup.unpack(*definition, &self.budget.limits, 0)?;
            layout.set_names(column_names(&defined)?);
        }
        Ok(layout)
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
        let about = |error: Error| error.about(layout.name.clone());
        let column = self.packed_column(layout).map_err(about)?;
        if column.ids().len() == usize_from_u32(table.row_count) {
            Ok(column)
        } else {
            Err(about(ModelFault::Layout.into()))
        }
    }

    fn packed_column(&mut self, layout: &ColumnLayout) -> Result<PackedColumn> {
        let ids = read_ids(
            &self.unpack(&layout.rows_file)?,
            &layout.segments,
            &mut self.budget,
        )?;
        let units = layout.column_type.units().unwrap_or(1);
        let values = match &layout.values {
            ValuesPlace::Dictionary(file) => {
                read_dictionary(&self.unpack(file)?, units, &mut self.budget)?
            }
            ValuesPlace::Scale { base, magnitude } => PackedValues::Scaled {
                base: base.ok_or(ModelFault::Layout)?,
                magnitude: magnitude.ok_or(ModelFault::Layout)? * f64::from(units),
            },
            ValuesPlace::Nowhere => PackedValues::Numbers(Box::default()),
        };
        PackedColumn::new(layout.column_type, ids, values)
            .ok_or_else(|| ModelFault::Dictionary.into())
    }

    /// Reads what the model has besides the rows of its tables.
    pub fn definitions(&self) -> Result<ReadDefinitions> {
        let mut files = DefinitionFiles::default();
        // The list of files can name one of them many times.
        let mut bytes_used = 0;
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
            let file = self.backup.unpack(index, &self.budget.limits, bytes_used)?;
            bytes_used += u64_from_usize(file.len());
            list.push(file);
        }

        read_definitions(&files)
    }

    fn unpack(&self, name: &str) -> Result<Vec<u8>> {
        let file = self.files.get(name).ok_or_else(|| missing(name))?;
        self.backup.unpack(*file, &self.budget.limits, 0)
    }

    /// The path of each file, relative to a folder of the machine that wrote it, with `\\` between
    /// the folders.
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.backup.paths()
    }

    /// The file at `index` of [`Self::paths`].
    pub fn file(&self, index: usize) -> Result<Vec<u8>> {
        self.backup.unpack(index, &self.budget.limits, 0)
    }
}

/// Other measures for a model, for [`ModelReader::with`].
#[derive(Debug)]
pub struct MeasureChange {
    change: Change,
    /// The measures that lose their key performance indicator.
    pub lost_kpis: Vec<String>,
}

impl ModelReader<Vec<u8>> {
    /// The same model after `change`. Every file but the script keeps its stored bytes.
    #[must_use]
    pub fn with(self, change: MeasureChange) -> BuiltModel {
        self.backup.with(change.change).into()
    }

    /// `None` if the script can't be changed for these measures.
    ///
    /// # Errors
    ///
    /// The archive or its script is damaged.
    pub fn measure_change(
        &self,
        measures: &[FormulaDefinition],
        pivot_measures: &[PivotMeasure],
    ) -> Result<Option<MeasureChange>> {
        let mut scripts = self.paths().enumerate();
        let place = scripts.find(|(_, path)| path.ends_with(file_names::SCRIPT));
        let (Some((index, _)), None) = (
            place,
            scripts.find(|(_, path)| path.ends_with(file_names::SCRIPT)),
        ) else {
            return Ok(None);
        };
        let Ok(xml) = String::from_utf8(self.file(index)?) else {
            return Ok(None);
        };
        let Some(changed) = change_script(&xml, measures, pivot_measures)? else {
            return Ok(None);
        };
        Ok(Some(MeasureChange {
            change: self.backup.change_of_file(index, changed.xml.as_bytes())?,
            lost_kpis: changed.lost_kpis,
        }))
    }
}

/// Notes a file with its place, if its name has this `end` and no newer one is known.
fn note_newest(known: &mut NewestFiles, (name, place): (&str, usize), end: &str) {
    if let Some((table, version)) = split_version(name, end) {
        let found = (version, place);
        let newest = known.entry(table.to_owned()).or_insert(found);
        *newest = found.max(*newest);
    }
}

/// The table and the version in `Sales.3.tbl.xml`. The names of the files of hierarchies and
/// relationships have a beginning of their own.
fn split_version<'n>(name: &'n str, end: &str) -> Option<(&'n str, u32)> {
    let name_and_version = name.strip_suffix(end)?;
    let (table, digits) = name_and_version.rsplit_once('.')?;
    let version = digits.parse().ok()?;
    let is_helper = ["H$", "R$", "U$"]
        .iter()
        .any(|start| table.starts_with(start));
    (!is_helper).then_some((table, version))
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
