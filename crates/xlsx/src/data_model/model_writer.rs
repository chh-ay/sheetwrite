//! Puts all files of a new data model in the order that Excel writes them.

use sheetwrite_base::number_conversion::u64_from_usize;

use super::backup::change::ChangedBackup;
use super::backup::write::{FileGroup, NewBackup, NewFile, NewPartition};
use super::definitions::server_objects::{self, ObjectPlace, SealedTexts};
use super::definitions::table_objects;
use super::file_names::{self, new_partition, new_script};
use super::new_model::{NewModel, PlacedModel, RowsOf, TableQuery};
use super::source_cipher::{sealed_connection, sealed_empty_password, KEY_FILE};
use super::table_files::TableFiles;
use crate::error::Result;
use crate::xml::writer::OpenTag;

const INFO_NAMESPACE: &str = r#" xmlns="http://schemas.microsoft.com/analysisservices/2003/ext""#;

struct GroupWriter<'a> {
    model: &'a PlacedModel<'a>,
    database_folder: String,
    cube_folder: String,
    groups: Vec<FileGroup>,
}

/// A new `xl/model/item.data` with all its rows. It needs nothing of the workbook any more, so the
/// workbook can change before the part is written.
#[derive(Debug)]
pub struct BuiltModel(Form);

#[derive(Debug)]
enum Form {
    New(NewBackup),
    /// The old model with other measures.
    Changed(ChangedBackup),
}

impl From<ChangedBackup> for BuiltModel {
    fn from(changed: ChangedBackup) -> Self {
        Self(Form::Changed(changed))
    }
}

impl BuiltModel {
    /// Hands all bytes of the part to `out`, piece by piece.
    ///
    /// # Errors
    ///
    /// `out` fails.
    pub fn write_to(&self, mut out: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
        match &self.0 {
            Form::New(backup) => backup.write_to(&mut out),
            Form::Changed(backup) => backup.write_to(&mut out),
        }
    }
}

impl NewModel<'_> {
    /// `rows_of` is asked for one column at a time.
    ///
    /// # Errors
    ///
    /// A definition names a table or a column that the model doesn't have, or `rows_of` fails.
    pub fn build(self, rows_of: &RowsOf<'_>) -> Result<BuiltModel> {
        let model = PlacedModel::new(self)?;
        let database_folder = format!("{}.0.db", model.id);
        let mut writer = GroupWriter {
            model: &model,
            database_folder: database_folder.clone(),
            cube_folder: format!(r"{database_folder}\Model.0.cub"),
            groups: Vec::new(),
        };
        writer.add_database();
        writer.add_cube();
        for table in 0..model.tables.len() {
            writer.add_measure_group(table);
        }
        let of_script = writer.place(&writer.cube_folder, &new_script());
        writer
            .groups
            .push(server_objects::script(&model, of_script));
        for table in 0..model.tables.len() {
            writer.add_dimension(table, rows_of)?;
        }
        for query in model.tables.iter().filter_map(|table| table.query) {
            writer.add_data_source(query);
        }
        let of_view = writer.place(&database_folder, "Sandbox.0.dsv.xml");
        writer.groups.extend(server_objects::view(&model, of_view));

        let partitions = model.tables.iter().map(|table| NewPartition {
            object_path: format!("LocalCube.{}.Model.{1}.{1}", model.id, table.name),
            name: table.name.to_owned(),
        });
        Ok(BuiltModel(Form::New(NewBackup {
            database: model.id.clone(),
            partitions: partitions.collect(),
            groups: writer.groups,
        })))
    }
}

impl GroupWriter<'_> {
    /// Of the next object. Its definition lies in `folder`, which is also where its files go.
    fn place(&self, folder: &str, definition: &str) -> ObjectPlace {
        ObjectPlace {
            object_id: self.model.object_id(u64_from_usize(self.groups.len()) + 1),
            folder: folder.to_owned(),
            definition: format!(r"{folder}\{definition}"),
        }
    }

    /// Of the next object, whose definition lies beside its folder and is named like it.
    fn place_beside(&self, folder: &str) -> ObjectPlace {
        ObjectPlace {
            definition: format!("{folder}.xml"),
            ..self.place(folder, "")
        }
    }

    fn add_database(&mut self) {
        let folder = &self.database_folder;
        let key = format!(r"{folder}\0.{}", file_names::KEY);
        let mut database = server_objects::database(self.model, self.place_beside(folder));
        database.files.push(NewFile::new(key, KEY_FILE.to_vec()));
        self.groups.push(database);
    }

    fn add_cube(&mut self) {
        let place = self.place_beside(&self.cube_folder);
        self.groups.push(server_objects::cube(self.model, place));
    }

    fn add_measure_group(&mut self, index: usize) {
        let table = &self.model.tables[index];
        let name = table.name;
        let folder = format!(r"{}\{name}.0.det", self.cube_folder);
        let place = self.place_beside(&folder);
        let group = table_objects::measure_group(self.model, index, place);
        self.groups.push(group);

        let place = ObjectPlace {
            folder: format!(r"{folder}\{name}.0.prt"),
            ..self.place(&folder, &new_partition(name))
        };
        let info = format!(r"{}\info.1.xml", place.folder);
        let mut partition = table_objects::partition(self.model, table, place);
        let content = partition_info_xml();
        partition.files.push(NewFile::new(info, content));
        self.groups.push(partition);
    }

    fn add_dimension(&mut self, table: usize, rows_of: &RowsOf<'_>) -> Result<()> {
        let placed = &self.model.tables[table];
        let name = placed.name;
        let folder = format!(r"{}\{name}.0.dim", self.database_folder);
        let data = TableFiles::pack(self.model, rows_of, table, &folder)?;
        let paths = data.iter().map(|file| &file.path[folder.len() + 1..]);
        let names = paths.collect::<Vec<_>>().join(";");
        let size = data.iter().map(|file| file.content.len()).sum();
        let info = format!(r"{folder}\info.1.xml");
        let definition = format!("{name}.1{}", file_names::TABLE);
        let place = ObjectPlace {
            folder,
            ..self.place(&self.database_folder, &definition)
        };
        let mut dimension = table_objects::dimension(self.model, table, place, &names, size);
        let content = dimension_info_xml(placed.columns.len() + 1);
        dimension.files.push(NewFile::new(info, content));
        dimension.files.extend(data);
        self.groups.push(dimension);
        Ok(())
    }

    fn add_data_source(&mut self, query: &TableQuery) {
        let folder = format!(r"{}\{}.0.ds", self.database_folder, query.data_source);
        // Two texts never begin with the same block.
        let number = u64_from_usize(self.groups.len());
        let sealed = SealedTexts {
            connection: sealed_connection(&query.name, 2 * number),
            password: sealed_empty_password(2 * number + 1),
        };
        let place = self.place_beside(&folder);
        let source = server_objects::data_source(self.model, query, place, &sealed);
        self.groups.push(source);
    }
}

fn partition_info_xml() -> Vec<u8> {
    let mut xml = String::new();
    let tag = OpenTag::new(&mut xml, "Partition").attribute_piece(INFO_NAMESPACE);
    tag.content().fixed(concat!(
        "<DataVersion>1</DataVersion><RigidAggVersion>-1</RigidAggVersion>",
        "<FlexAggVersion>-1</FlexAggVersion><DataIndexVersion>-1</DataIndexVersion>",
        "<RigidIndexVersion>-1</RigidIndexVersion><FlexIndexVersion>-1</FlexIndexVersion>",
    ));
    xml.into_bytes()
}

/// Says for each column that no old form of its order is stored.
fn dimension_info_xml(column_count: usize) -> Vec<u8> {
    let mut xml = String::new();
    let tag = OpenTag::new(&mut xml, "Dimension").attribute_piece(INFO_NAMESPACE);
    let mut info = tag.content();
    info.fixed(concat!(
        "<DataVersion>0</DataVersion><IndexVersion>0</IndexVersion>",
        "<DecodeStoreVersion>-1</DecodeStoreVersion><LevelStoreVersion>-1</LevelStoreVersion>",
    ));

    let mut list = info.child("Properties").content();
    for _ in 0..column_count {
        list.fixed(concat!(
            "<Property><ParentChild>false</ParentChild><MapDataset>",
            "<m_cbOffsetHeader>9223372036854775808</m_cbOffsetHeader>",
            "<m_cbOffsetData>9223372036854775808</m_cbOffsetData><m_cRecord>0</m_cRecord>",
            "<m_cSegment>0</m_cSegment><m_mskFormat>269484288</m_mskFormat>",
            "<m_cbHeader>0</m_cbHeader><m_cPath>0</m_cPath><m_cData>0</m_cData>",
            "<m_cSegmentIndex>4294967295</m_cSegmentIndex><MapDataIndices/><MinMaxValues/>",
            "</MapDataset><Depth>0</Depth><Balanced>false</Balanced><HasHoles>false</HasHoles>",
            "</Property>",
        ));
    }
    list.end();
    info.end();
    xml.into_bytes()
}

#[cfg(test)]
mod tests;
