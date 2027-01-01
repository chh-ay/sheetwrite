//! The elements that Excel writes into every definition of a data model. An element that isn't here,
//! or that says something else than it always does, is something that a person made and that a model
//! written anew doesn't have.

use rustc_hash::FxHashMap;

/// What an element always says: nothing or other elements, the text after `=`, or, for `*`, anything.
/// `Currency` is the sign in a column's format, which counts as a lost format by its text. One text
/// has no addresses in it, so that only the module for data models carries it.
const USUAL: &str = "
Actions AggregateFunction=Count AggregationDesignFileList AggregationPrefix
AggregationStorage=Regular AggregationUsage=Default AllMemberAggregationUsage=Default
AllMemberName AllMemberTranslations AllowDuplicateNames=true Annotation Annotations
AssemblyFileList=* AssociatedMeasureGroupID Attribute AttributeAllMemberName
AttributeAllMemberTranslations AttributeHierarchyDisplayFolder=* AttributeHierarchyEnabled=true
AttributeHierarchyOptimizedState=FullyOptimized AttributeHierarchyOrdered=true
AttributeHierarchyProcessingState=Processed AttributeHierarchyVisible=* AttributeID=*
AttributeRelationship AttributeRelationships Attributes BackColor CacheVersion=* CalcVersion=*
CalculationProperties CalculationProperty CalculationReference=* CalculationType=Member
Cardinality=* Collation=* ColumnID=* Command Commands CreatedTimestamp=* Cube CubeDimensionID=*
CubeID=* Currency CurrentStorageMode=InMemory CurrentStringStoresCompatibilityLevel=*
DataAggregation=DataAndCacheAggregatable DataFileList=* DataIDVersion=* DataSize=*
DataSourceViewID=* DataType=* DataVersion=* DatabaseID=* DefaultAggregateFunction=* DefaultMeasure
DefaultMember DefaultScript=true DependsOnDimensionID=* Description=* Dimension DimensionID=*
Dimensions DiscretizationBucketCount=0 DiscretizationMethod=None DisplayFolder=* Enabled=*
ErrorConfiguration EstimatedCount=* EstimatedRows=* EstimatedSize=* Expression=* FontFlags
FontName FontSize ForceRebuildInterval=-PT1S ForeColor Format FormatString=* FromRelationshipEnd
GroupingBehavior=EncourageGrouping HideMemberIf=Never Hierarchies Hierarchy HierarchyID=*
HierarchyUniqueNameStyle=IncludeDimensionName ID=* IgnoreUnrelatedDimensions=true
IncDataIDVersion=* InferredDatatype=* InstanceSelection=None IntermediateCubeDimensionID=*
IntermediateGranularityAttributeID=* InternalStringStoresCompatibilityLevel=*
InvalidXmlCharacters=Remove IsAggregatable=true IsSimpleMeasure=true KeyColumn KeyColumns
KeyDuplicate=ReportAndStop KeyErrorAction=ConvertToUnknown KeyErrorLimit=*
KeyErrorLimitAction=StopProcessing KeyErrorLogFile KeyNotFound=IgnoreError
KeyUniquenessGuarantee=false Kpis Language=* LastBindingChange=* LastProcessed=*
LastSchemaUpdate=* LastUpdate=* Latency=-PT1S Level Levels Load Materialization=Regular
MdxMissingMemberMode=Default MdxScript Measure MeasureExpression MeasureGroup
MeasureGroupFileList=* Measures MemberKeysUnique=NotUnique MemberNamesUnique=false
MemberUniqueNameStyle=Native MembersWithData=NonLeafDataVisible MembersWithDataCaption
MiningModelID Multiplicity=* Name=* NameColumn NamingTemplate NamingTemplateTranslations
NonEmptyBehavior NotificationTechnique=Client NullKeyConvertedToUnknown=IgnoreError
NullKeyNotAllowed=ReportAndStop NullProcessing=* ObjectDefinition ObjectID=* ObjectVersion=*
OnlineMode=Immediate OptimizedState=FullyOptimized Optionality=Mandatory OrderBy=*
OrderByAttributeID=* OrderByKey=false Ordinal=* OverrideBehavior=None ParentObject
PartitionFileList=* PermissionFileList=* PersistLocation=* PerspectiveFileList=* ProactiveCaching
ProcessingMode=Regular ProcessingPriority=0 ProcessingState=Processed RaggedHoleState=None
Relationship RelationshipID=* RelationshipType=Flexible Relationships Role
ScriptCacheProcessingMode=Regular ScriptErrorHandlingMode=IgnoreNone ShareDimensionStorage=Shared
SilenceInterval=-PT1S SilenceOverrideInterval=-PT1S Source SourceAttributeID=* StorageLocation
StorageMode=InMemory StringStoresCompatibilityLevel=* StructureType=* StructureVersion=*
System=false TableID=* Text=* ToRelationshipEnd Translations Type=* UnknownMember=AutomaticNull
UnknownMemberName=* UnknownMemberTranslations Usage=* Value=* Visible=* VisualizationProperties
WriteEnabled=false
";

pub(super) struct UsualElements(FxHashMap<&'static str, &'static str>);

impl UsualElements {
    pub(super) fn new() -> Self {
        let words = USUAL.split_ascii_whitespace();
        Self(
            words
                .map(|word| word.split_once('=').unwrap_or((word, "")))
                .collect(),
        )
    }

    /// The same name, and what the element always says.
    pub(super) fn find(&self, name: &[u8]) -> Option<(&'static str, &'static str)> {
        let found = self.0.get_key_value(std::str::from_utf8(name).ok()?);
        found.map(|(name, usual)| (*name, *usual))
    }
}

pub(super) fn is_usual(usual: &str, text: &str) -> bool {
    usual == "*" || text.is_empty() || text == usual
}
