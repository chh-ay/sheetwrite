//! What a workbook contains, and the changes made to it. Formulas are text
//! here: the engine parses them, rewrites them and applies the changes.

mod address;
mod cells;
mod chart;
mod data_model;
mod document;
mod drawing;
mod edit;
mod pivot;
mod problem;
mod query;
mod record;
mod repeats;
mod rule;
mod sha256;
mod sheet;
mod sorted_positions;
mod style;
mod table;

pub use address::{
    A1Reference, AddressError, Areas, CellReference, ColumnId, ColumnName, ReferencedAreas,
    SheetArea,
};
pub use cells::{
    in_letters_of, BlockCell, BlockContent, BlockError, BlockFormula, BlockParts, BlockSize,
    BlockStyles, CellBlock, CellBlockBuilder, CellOffset, CellSource, CellText, CountedText,
    Formula, FormulaId, FormulaReference, FormulaReferences, Link, LinkLabel, LinkTarget, Merge,
    MergeArea, NewFormula, Note, NoteText, ReadError, ReferenceEnd, ReferenceLines, ScalarValue,
    SheetCell, SpillHolder, TextId, WebAddress, WORD_LISTS,
};
pub use chart::{
    AxisBounds, AxisLabelPosition, CategoryAxisType, Chart, ChartAxes, ChartAxis, ChartData,
    ChartLegend, ChartLine, ChartPaint, ChartPalette, ChartSeries, ChartShape, ChartText,
    ChartType, DataLabelPosition, DataLabels, DataTable, DeletedEntries, GapWidth, Grouping,
    HoleSize, LegacyChartStyle, LegendPosition, LineCap, LineCompound, LineDash, LineJoin,
    MajorUnit, Marker, MarkerSize, MarkerSymbol, Overlap, OwnPlot, PivotChartData, PivotSeries,
    PivotSeriesItems, PivotSeriesList, PlotType, SeriesFormat, SeriesList, SeriesName,
    SeriesSource, SeriesValue, SeriesValues, ValueFieldPosition, ValueFields,
};
pub use data_model::{
    CalculatedColumn, DateTable, DaxFormula, ExcelTableId, Hierarchy, HierarchyLevels, Measure,
    ModelColumn, ModelName, Relationship, StoredColumn, StoredColumnType, StoredColumns,
    StoredRowCount, StoredTable,
};
pub use document::{
    change_answer, document_as_changes, move_answer, objects_answer, positions_of_merges_on_tables,
    problems_answer, refusal_answer, shifted_areas, BoxedOnDemandObject, ChangeError, DefinedName,
    Document, DocumentChanges, DocumentObject, DocumentRefusal, MovedDocument, MovedObjects,
    NameTarget, NameText, ObjectChange, ObjectChanges, ObjectId, ObjectKey, ObjectRefusal,
    ObjectScope, ObjectType, Objects, OnDemandObject, RenamedColumn, RowsToRemove, SheetId,
    ShiftedObjects, TabAndObjectChanges, TypedHeaders,
};
pub use drawing::{
    AltText, Anchor, AnchorAtCell, AnchorAtPosition, AxisEnd, Corner, DashboardBox,
    DashboardContent, DashboardItem, DashboardMeasure, DashboardSlicer, EmptyCells, Emu, Image,
    ImageFormat, ImageId, ImageRefusal, Images, Layer, Picture, Size, Span, Sparkline,
    SparklineColors, SparklineGroup, SparklineType, Sparklines,
};
pub use edit::{
    apply_edits, check_edits, edits_from_json, ActionId, AfterEarlier, AfterMove, AfterRefusal,
    AllowedChange, CalculatedCells, CellInput, CellInputs, CellStyles, Change, ChangeRefusal,
    Chosen, ClearedPart, ClearedParts, CopiedCells, CopiedContent, CopiedPart, CopiedParts,
    CopiedStyles, DeleteShift, DestinationMode, Direction, EarlierLines, Edit, EditAction,
    EditEffects, EditOptions, EditResult, EditStatus, EditableWorkbook, EditedSheet,
    EditedWorkbook, FillKind, FillLists, FillRule, FormulaFollow, InsertShift, KeptCells,
    KeptContent, KeptPiece, ListedStep, LockState, MadeBy, MoveRefusal, MovedCells, NewPlace,
    NewPlaces, NewStep, NextTry, NoOrder, NoRoom, NoTyping, OmittedCounts, OnRefusedCell,
    OthersCells, OthersLines, Outcome, PartPlace, PassedEdit, Permissions, Problems,
    ProtectedWorkbook, Refusal, RowSort, RuleAnswer, RuleValue, ScatteredCells, StepId, StepLimits,
    StepPart, TakenStep, TriedCell, TypedCells, Undo, UndoList, UndoSteps, WrittenAs, WrittenCells,
};
pub use pivot::{
    ColumnOffset, ComparedPivotItem, GroupedDayCount, ItemsWithoutData, Pivot, PivotAggregation,
    PivotAxis, PivotAxisPosition, PivotBaseItem, PivotCalculation, PivotCaption,
    PivotCollapsedItems, PivotComparison, PivotDateGroups, PivotDatePart, PivotDateSpan,
    PivotField, PivotFieldId, PivotFieldLayout, PivotFieldSource, PivotFieldSubtotals,
    PivotFieldSummary, PivotFields, PivotForm, PivotFormula, PivotGroup, PivotGroupWidth,
    PivotGrouping, PivotIndent, PivotItemName, PivotItemNames, PivotItems, PivotLabel,
    PivotLabelFilter, PivotLabelRange, PivotLayout, PivotNamedGroup, PivotNamedGroups,
    PivotNumberGroups, PivotNumberRange, PivotOwnText, PivotProblem, PivotRank, PivotRankAmount,
    PivotRankUnit, PivotShownAs, PivotSort, PivotSource, PivotStyle, PivotSubtotals, PivotValue,
    PivotValueCondition, PivotValueFilter, PivotValueIndex, PivotValueSort, PivotValueSource,
    PivotValues, Slicer, SlicerColumnCount, SlicerConnection, SlicerConnections, Timeline,
    TimelineLevel, WholeDate,
};
pub use problem::{
    AffectedFormulas, FileProblems, Loss, Places, Problem, ProblemCode, ProblemObject,
    ProblemSeverity,
};
pub use query::{
    CsvSource, Delimiter, HostSource, JsonSource, NewQueryColumn, PublicLocator, QueryAggregate,
    QueryAggregates, QueryColumn, QueryColumnIds, QueryColumnType, QueryColumns, QueryComparison,
    QueryCondition, QueryConditions, QueryGrouping, QueryJoin, QueryJoinKey, QueryJoinKeys,
    QueryJoinKind, QueryName, QueryOperator, QueryOutput, QueryRename, QueryRenames, QuerySource,
    QueryStep, QuerySteps, QuerySummary, QueryTableName, QueryTextSearch, QueryTypeChange,
    QueryUnpivot, RecordPath, SavedQuery, SourceId,
};
pub use record::{
    from_json, from_json_with, is_within, to_json, FiniteNumber, Input, KeptText, OnDemandCode,
    Record, RecordError, ShortText,
};
pub use rule::{
    AlertMessage, AlertStyle, AlertTitle, AverageCondition, BarAxis, BarLengths, BarPercent,
    Bounds, CellState, CheckboxCondition, ColorPoint, ColorScale, ComparedCondition,
    ConditionalFormat, DataBar, DeviationCount, FormatCondition, FormatPriority, Icon, IconBand,
    IconSet, IconSetName, ListCondition, ListItems, ListValues, RangeEnd, RankCount,
    RelativePeriod, RuleComparison, RuleOperand, TextCondition, TextTest, Threshold, TopCondition,
    ValidationAlert, ValidationCondition, ValidationPrompt, ValidationRule,
};
pub use sheet::{
    AlgorithmName, Base64Text, FrozenColumnCount, FrozenPanes, FrozenRowCount, HeaderAndFooter,
    Inches, LegacyHash, LineDefaults, NamedView, PageBreaks, PageCount, PageCounts, PageMargins,
    PageNumber, PageOrientation, PageSetup, PageText, PageTexts, PaperNumber, PasswordCheck,
    PasswordHash, PrintPercent, PrintSize, PrintedErrors, PrintedNotes, ProtectedRange, RoundCount,
    SettingsChange, SheetAction, SheetCondition, SheetConditions, SheetName, SheetNameFault,
    SheetProtection, SheetSettings, SheetView, SheetViewFilter, SheetVisibility, Tab, TabChange,
    TabRefusal, TableCondition, TableConditions, TableViewFilter, Tabs, TitleColumns, TitleRows,
    ViewFilter, ViewFilters, ViewLayout, WorkbookProtection, ZoomPercent,
};
pub use style::{
    style_problem, Alignment, Border, Borders, BuiltInFormat, CellProtection, Color, ColumnPatch,
    ColumnSettings, DiagonalBorder, Fill, Font, FontFamily, FontName, FontSize, FormatCode,
    Fraction, Gradient, GradientShape, GradientStop, GradientStops, GroupDepth, HeightInPoints,
    HeightSource, HorizontalAlignment, Indent, InnerRectangle, LineRuns, LineSettings, LineStyle,
    LineValue, LineWidth, NumberFormat, PaintedDash, PaintedLine, PaletteIndex, Pattern,
    PatternFill, ReadingOrder, RelativeIndent, Rgb, RotationDegrees, RowHeight, RowPatch,
    RowSettings, Style, StyleId, StyleRun, StyleRuns, StyleTable, TextPosition, TextRotation,
    ThemeColor, ThemeFont, ThemePalette, Tint, Underline, VerticalAlignment, WidthInDigits,
    CELL_FORMATS_MAX,
};
pub use table::{
    ColumnTotal, Comparison, ComparisonJoin, ComparisonOperator, Comparisons, CustomList,
    DatePeriod, DatePeriods, Day, DynamicFilter, FilterColor, FilterColumn, FilterColumns,
    FilterCondition, HeaderText, Hour, ListEntry, ListedValues, Month, Operand, OperandText,
    RowOrder, SecondComparison, SheetFilter, ShownText, ShownTexts, Sixtieth, SortBy, SortKey,
    SortKeys, SortedRows, Table, TableColumn, TableColumns, TableFilter, TableFilterColumn,
    TableFilterColumns, TableName, TableSortKey, TableSortKeys, TableStyle, TopCount, TopValues,
    TotalsFunction, ValueOrder, Year,
};
