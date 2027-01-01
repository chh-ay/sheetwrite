//! Puts all files of a new data model in the order that Excel writes them.

use sheetwrite_base::number_conversion::u64_from_usize;

use super::backup::write::{FileGroup, NewBackup, NewFile, NewPartition};
use super::definitions::server_objects::{
    cube_xml, data_source_xml, database_xml, script_xml, view_xml, SealedTexts,
};
use super::definitions::table_objects::{dimension_xml, measure_group_xml, partition_xml};
use super::file_names::{self, new_partition, new_script};
use super::new_model::{NewModel, PlacedModel, RowsOf, TableQuery};
use super::source_cipher::{sealed_connection, sealed_empty_password, KEY_FILE};
use super::table_files::TableFiles;
use crate::error::Result;
use crate::xml::writer::OpenTag;

/// The numbers of `SdfFileGroupClassEnum` ([MS-XLDM] 2.1.2.3.1.3.1.1).
const DATABASE: u32 = 100_002;
const DATA_SOURCE: u32 = 100_003;
const DIMENSION: u32 = 100_006;
const CUBE: u32 = 100_010;
const MEASURE_GROUP: u32 = 100_016;
const PARTITION: u32 = 100_021;
const VIEW: u32 = 100_053;
const SCRIPT: u32 = 100_060;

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
pub struct BuiltModel(NewBackup);

impl BuiltModel {
    /// Hands all bytes of the part to `out`, piece by piece.
    ///
    /// # Errors
    ///
    /// `out` fails.
    pub fn write_to(&self, mut out: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
        self.0.write_to(&mut out)
    }
}

impl NewModel<'_> {
    /// `rows_of` is asked for one column at a time.
    ///
    /// # Errors
    ///
    /// A definition names a table or a column that the model doesn't have, or `rows_of` fails.
    pub fn build(&self, rows_of: &RowsOf<'_>) -> Result<BuiltModel> {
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
        writer.add_script();
        for table in 0..model.tables.len() {
            writer.add_dimension(table, rows_of)?;
        }
        for query in model.tables.iter().filter_map(|table| table.query) {
            writer.add_data_source(query);
        }
        writer.add_view();

        let partitions = model.tables.iter().map(|table| NewPartition {
            object_path: format!("LocalCube.{}.Model.{1}.{1}", model.id, table.name),
            name: table.name.to_owned(),
        });
        Ok(BuiltModel(NewBackup {
            database: model.id.clone(),
            partitions: partitions.collect(),
            groups: writer.groups,
        }))
    }
}

impl GroupWriter<'_> {
    /// Each object has an id of its own, which its definition repeats.
    fn new_id(&self) -> String {
        self.model.object_id(u64_from_usize(self.groups.len()) + 1)
    }

    /// The group's name is its id, unless the caller gives it another one.
    fn add(&mut self, class: u32, id: &str, folder: String, files: Vec<NewFile>) -> &mut FileGroup {
        self.groups.push_mut(FileGroup {
            class,
            id: id.to_owned(),
            name: id.to_owned(),
            version: u32::from(matches!(class, DIMENSION | PARTITION)),
            folder,
            object_id: self.new_id(),
            files,
        })
    }

    fn add_database(&mut self) {
        let folder = self.database_folder.clone();
        let files = vec![
            NewFile::new(
                format!("{folder}.xml"),
                database_xml(self.model, &self.new_id()),
            ),
            NewFile::new(
                format!(r"{folder}\0.{}", file_names::KEY),
                KEY_FILE.to_vec(),
            ),
        ];
        self.add(DATABASE, &self.model.id, folder, files).name =
            "Microsoft_SQLServer_AnalysisServices".to_owned();
    }

    fn add_cube(&mut self) {
        let folder = self.cube_folder.clone();
        let file = NewFile::new(
            format!("{folder}.xml"),
            cube_xml(self.model, &self.new_id()),
        );
        self.add(CUBE, "Model", folder, vec![file]);
    }

    fn add_measure_group(&mut self, table: usize) {
        let name = self.model.tables[table].name;
        let folder = format!(r"{}\{name}.0.det", self.cube_folder);
        let group = NewFile::new(
            format!("{folder}.xml"),
            measure_group_xml(self.model, table, &self.new_id()),
        );
        self.add(MEASURE_GROUP, name, folder.clone(), vec![group]);

        let partition_folder = format!(r"{folder}\{name}.0.prt");
        let files = vec![
            NewFile::new(
                format!(r"{folder}\{}", new_partition(name)),
                partition_xml(self.model, table, &self.new_id()),
            ),
            NewFile::new(
                format!(r"{partition_folder}\info.1.xml"),
                partition_info_xml(),
            ),
        ];
        self.add(PARTITION, name, partition_folder, files);
    }

    fn add_script(&mut self) {
        let folder = self.cube_folder.clone();
        let file = NewFile::new(
            format!(r"{folder}\{}", new_script()),
            script_xml(self.model, &self.new_id()),
        );
        self.add(SCRIPT, "MdxScript", folder, vec![file]);
    }

    fn add_dimension(&mut self, table: usize, rows_of: &RowsOf<'_>) -> Result<()> {
        let placed = &self.model.tables[table];
        let name = placed.name;
        let folder = format!(r"{}\{name}.0.dim", self.database_folder);
        let data = TableFiles::pack(self.model, rows_of, table, &folder)?;
        let names: Vec<&str> = data
            .iter()
            .map(|file| &file.path[folder.len() + 1..])
            .collect();
        let size = data.iter().map(|file| file.content.len()).sum();
        let definition = dimension_xml(self.model, table, &self.new_id(), &names.join(";"), size);

        let mut files = vec![
            NewFile::new(
                format!(r"{}\{name}.1{}", self.database_folder, file_names::TABLE),
                definition,
            ),
            NewFile::new(
                format!(r"{folder}\info.1.xml"),
                dimension_info_xml(placed.columns.len() + 1),
            ),
        ];
        files.extend(data);
        self.add(DIMENSION, name, folder, files);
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
        let file = NewFile::new(
            format!("{folder}.xml"),
            data_source_xml(self.model, query, &self.new_id(), &sealed),
        );
        self.add(DATA_SOURCE, &query.data_source, folder, vec![file])
            .name
            .clone_from(&query.connection);
    }

    fn add_view(&mut self) {
        if let Some(content) = view_xml(self.model, &self.new_id()) {
            let folder = self.database_folder.clone();
            let path = format!(r"{folder}\Sandbox.0.dsv.xml");
            self.add(VIEW, "Sandbox", folder, vec![NewFile::new(path, content)]);
        }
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
