//! Packs a table: the rows and values of its columns, the rows of its relationships, the members of
//! its hierarchies, and the stores that describe them.

use std::borrow::Cow;
use std::cell::RefCell;

use rustc_hash::FxHashMap;
use sheetwrite_document::{PackedColumn, StoredColumnType};

use super::backup_writer::NewFile;
use super::hierarchy_members::Members;
use super::new_model::{ColumnPlace, PlacedModel, PlacedRelationship, RowsOf};
use super::packing::{
    dictionary_file, id_of, ids_by_place_file, index_of, members_file, packed_rows,
    places_by_id_file, relationship_file, row_numbers_file, segment_sizes, NewColumn, NewValues,
    OrderLayout,
};
use super::table_store_writer::{
    helper_store_xml, write_hierarchy, HelperColumn, HelperRecords, RelationshipEntry, TableStore,
    ValueColumn,
};
use crate::error::Result;
use crate::xml::writer::Element;
use sheetwrite_base::number_conversion::u32_from_usize;

pub(super) struct TableFiles<'m, 'a, 'r> {
    model: &'m PlacedModel<'a>,
    rows_of: &'m RowsOf<'r>,
    table: usize,
    /// With `\` between the folders.
    folder: String,
    files: Vec<NewFile>,
}

impl<'m, 'a, 'r> TableFiles<'m, 'a, 'r> {
    /// All files of the table at `table`, which lie in `folder`.
    pub(super) fn pack(
        model: &'m PlacedModel<'a>,
        rows_of: &'m RowsOf<'r>,
        table: usize,
        folder: &str,
    ) -> Result<Vec<NewFile>> {
        let mut files = TableFiles {
            model,
            rows_of,
            table,
            folder: folder.to_owned(),
            files: Vec::new(),
        };
        let store = files.pack_all()?;
        let name = model.tables[table].name;
        files.add(format!("{name}.0.tbl.xml"), store.into_bytes());
        Ok(files.files)
    }

    fn add(&mut self, name: String, content: Vec<u8>) {
        let path = format!(r"{}\{name}", self.folder);
        self.files.push(NewFile::new(path, content));
    }

    fn rows(&self, column: usize) -> Result<Cow<'r, PackedColumn>> {
        let table = self.table;
        (self.rows_of)(ColumnPlace { table, column })
    }

    /// Gives the store of the table.
    fn pack_all(&mut self) -> Result<String> {
        let table = &self.model.tables[self.table];
        let row_count = match table.columns.first() {
            Some(_) => self.rows(0)?.ids().len(),
            None => 0,
        };
        let sizes = segment_sizes(row_count);
        let store = TableStore {
            table: table.name,
            row_number: table.row_number(),
            segment_sizes: &sizes,
        };

        // Each of the three adds to the same files, one after the other.
        let shared = RefCell::new(self);
        store.xml(
            |list| {
                let mut files = shared.borrow_mut();
                for column in 0..table.columns.len() {
                    files.pack_column(column, list)?;
                }

                let name = format!("0.{}.{}.0.idf", table.name, table.row_number());
                files.add(name, row_numbers_file(row_count));
                Ok(())
            },
            |list| shared.borrow_mut().pack_relationships(list),
            |list| shared.borrow_mut().pack_hierarchies(list),
        )
    }

    fn pack_column(&mut self, place: usize, list: &mut Element<'_>) -> Result<()> {
        let table = &self.model.tables[self.table];
        let column = &table.columns[place];
        let rows = self.rows(place)?;
        let values = NewColumn::new(&rows);
        let packed = packed_rows(&values.ids);
        let stored = ValueColumn {
            table: table.name,
            name: column.name,
            is_calculated: column.formula.is_some(),
            role: column.role,
            type_number: type_number(column.column_type),
            values: &values,
            segments: &packed.segments,
        };
        stored.write_into(list);

        let of_column = format!("0.{}.{}", table.name, column.name);
        self.add(format!("{of_column}.0.idf"), packed.file);
        // Excel writes no dictionary for a column of blanks.
        if values.values.count() > 0 {
            let file = dictionary_file(&values.values);
            self.add(format!("{of_column}.dictionary"), file);
        }

        let store = format!("H${}${}", table.name, column.name);
        let records = HelperRecords::InSegments(OrderLayout::of(&values));
        let helper = |name, settings| HelperColumn {
            name,
            settings,
            is_of_hierarchy: false,
            bits_per_row: u32::BITS,
            first: 0,
        };
        let helpers = [helper("POS_TO_ID", 7), helper("ID_TO_POS", 5)];
        let xml = helper_store_xml(&store, 4, records, &helpers)?;
        self.add(format!("{store}.0.tbl.xml"), xml.into_bytes());
        self.add(
            format!("0.{store}.POS_TO_ID.0.idf"),
            ids_by_place_file(&values),
        );
        self.add(
            format!("0.{store}.ID_TO_POS.0.idf"),
            places_by_id_file(&values),
        );
        Ok(())
    }

    fn pack_relationships(&mut self, list: &mut Element<'_>) -> Result<()> {
        let model = self.model;
        for relationship in &model.relationships {
            if relationship.foreign_key.table != self.table {
                continue;
            }

            let rows = self.rows_of_keys(relationship)?;
            let entry = RelationshipEntry {
                id: &relationship.id,
                foreign_key: model.names_of(relationship.foreign_key),
                primary_key: model.names_of(relationship.primary_key),
                record_count: rows.len(),
            };
            entry.write_into(list);

            let (file, bits_per_row) = relationship_file(&rows);
            let store = entry.store();
            let index = HelperColumn {
                name: "INDEX",
                settings: 3,
                is_of_hierarchy: false,
                bits_per_row,
                first: -1,
            };
            let records = HelperRecords::InOneSegment(rows.len());
            let xml = helper_store_xml(&store, 2, records, &[index])?;
            self.add(format!("0.{store}.INDEX.0.idf"), file);
            self.add(format!("{store}.0.tbl.xml"), xml.into_bytes());
        }
        Ok(())
    }

    /// For each id of the foreign key, the row with this primary key, or -1.
    fn rows_of_keys(&self, relationship: &PlacedRelationship) -> Result<Vec<i32>> {
        let foreign = (self.rows_of)(relationship.foreign_key)?;
        let primary = (self.rows_of)(relationship.primary_key)?;
        let foreign_keys = NewColumn::new(&foreign);
        let primary_keys = NewColumn::new(&primary);

        let mut row_of_id = vec![-1; primary_keys.id_count()];
        for (row, id) in primary_keys.ids.iter().enumerate().rev() {
            row_of_id[index_of(*id)] = u32_from_usize(row).cast_signed();
        }
        let mut rows_by_key = FxHashMap::default();
        for place in 0..primary_keys.values.count() {
            let row = row_of_id[index_of(id_of(place))];
            rows_by_key.insert(Key::of(&primary_keys.values, place), row);
        }

        let mut rows = vec![-1; index_of(PackedColumn::FIRST_ID)];
        let found = (0..foreign_keys.values.count()).map(|place| {
            let key = Key::of(&foreign_keys.values, place);
            rows_by_key.get(&key).copied().unwrap_or(-1)
        });
        rows.extend(found);
        Ok(rows)
    }

    fn pack_hierarchies(&mut self, list: &mut Element<'_>) -> Result<()> {
        let table = &self.model.tables[self.table];
        for hierarchy in &table.hierarchies {
            let places = hierarchy.levels.iter();
            let rows = places
                .map(|level| self.rows(*level))
                .collect::<Result<Vec<_>>>()?;
            let levels: Vec<_> = rows.iter().map(|level| NewColumn::new(level)).collect();
            let members = Members::of(&levels);

            let store = format!("U${}${}", table.name, hierarchy.name);
            let names = hierarchy
                .levels
                .iter()
                .map(|level| table.columns[*level].name);
            let starts: Vec<_> = names.zip(members.level_starts.iter().copied()).collect();
            write_hierarchy(list, hierarchy.name, &store, &starts);

            let columns = [
                ("MULTI_LEVEL_ID", 16, 0, &members.ids),
                ("PARENT_POS", 8, Members::NONE, &members.parents),
                ("FIRST_CHILD_POS", 9, Members::NONE, &members.first_children),
                ("CHILD_COUNT", 17, Members::NONE, &members.child_counts),
            ];
            for (name, _, first, values) in columns {
                self.add(
                    format!("0.{store}.{name}.0.idf"),
                    members_file(values, first),
                );
            }
            let helpers = columns.map(|(name, settings, first, _)| HelperColumn {
                name,
                settings,
                is_of_hierarchy: true,
                bits_per_row: u32::BITS,
                first,
            });
            let records = HelperRecords::InOneSegment(members.ids.len());
            let xml = helper_store_xml(&store, 5, records, &helpers)?;
            self.add(format!("{store}.0.tbl.xml"), xml.into_bytes());
        }
        Ok(())
    }
}

/// Keys are equal as the engine compares them: texts without case.
#[derive(PartialEq, Eq, Hash)]
enum Key {
    Text(String),
    Number(u64),
}

impl Key {
    fn of(values: &NewValues<'_>, place: usize) -> Self {
        match values {
            NewValues::Texts(texts) => Self::Text(texts[place].to_lowercase()),
            // Adding 0 makes a negative zero positive.
            NewValues::Longs(numbers) | NewValues::Reals(numbers) => {
                Self::Number((numbers[place] + 0.0).to_bits())
            }
        }
    }
}

const fn type_number(column_type: StoredColumnType) -> u8 {
    match column_type {
        StoredColumnType::Text => 130,
        StoredColumnType::WholeNumber => 20,
        StoredColumnType::Decimal | StoredColumnType::Currency => 5,
        StoredColumnType::Date => 7,
        StoredColumnType::Logical => 11,
    }
}
