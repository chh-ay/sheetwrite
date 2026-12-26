use sheetwrite_base::Axis;

use crate::line_runs::{GroupedLine, LinePatch, LineSettings, LineValue};
use crate::record::{choice, decimal_number, record, whole_number};
use crate::record::{Fields, Input, ObjectWriter, Record};
use crate::style::{Style, POINTS_PER_PIXEL};

decimal_number! {
    HeightInPoints, 0.0..=409.5
}

decimal_number! {
    /// As a screen of 96 dots per inch shows it: four pixels are three points.
    HeightInPixels, 0.0..=546.0
}

impl HeightInPoints {
    /// As [`HeightInPixels`] counts.
    #[must_use]
    pub fn pixels(self) -> f64 {
        self.get() / POINTS_PER_PIXEL
    }
}

impl From<HeightInPixels> for HeightInPoints {
    fn from(height: HeightInPixels) -> Self {
        Self(height.get() * POINTS_PER_PIXEL)
    }
}

decimal_number! {
    /// In digits of the workbook's default font, with the space beside the text,
    /// as a file has it. Excel shows a width without that space.
    WidthInDigits, 0.0..=256.0
}

whole_number! {
    /// How many groups are around a row or column.
    GroupDepth(u8), 1..=7
}

choice! {
    HeightSource {
        /// A person or an app set it.
        Set = "set",
        /// It fits the text in the row, so it changes with the text and its font.
        FitsText = "fitsText",
    }
}

record! {
    RowHeight {
        points: HeightInPoints = "points",
        source: HeightSource = "source",
    }
}

/// The settings of a line, and the patch that changes some of them. In JSON a
/// patch has the settings it changes; `null` stands for the default.
macro_rules! line_settings {
    ($axis:expr, $settings:ident, $patch:ident {
        $($(#[$attribute:meta])* $field:ident: $type:ty = $name:literal),* $(,)?
    }) => {
        record! {
            #[derive(Default)]
            $settings {
                $($(#[$attribute])* $field: $type = $name),*
            }
        }

        /// A new value for each setting that changes.
        #[derive(Clone, Debug, Default, PartialEq, Eq)]
        pub struct $patch {
            $(pub $field: Option<$type>),*
        }

        impl Record for $patch {
            fn read(input: &mut Input<'_, '_>) -> Self {
                let fields = Fields::open(input, &[$($name),*]);
                Self {
                    $($field: fields.has($name).then(|| fields.field($name))),*
                }
            }

            fn write(&self, out: &mut String) {
                let mut object = ObjectWriter::open(out);
                $(if let Some(value) = &self.$field {
                    object.field_always($name, value);
                })*
                object.close();
            }
        }

        impl LineValue for $settings {
            const AXIS: Axis = $axis;

            fn between(above: &Self, below: &Self) -> Self {
                let around_both = above.group_depth.zip(below.group_depth);
                Self {
                    group_depth: around_both.map(|(one, other)| {
                        if one.get() < other.get() { one } else { other }
                    }),
                    ..Self::default()
                }
            }
        }

        impl LineValue for $patch {
            const AXIS: Axis = $axis;

            /// The rest of a patch doesn't reach lines that it didn't know.
            fn between(above: &Self, below: &Self) -> Self {
                let is_same = above.group_depth == below.group_depth;
                Self {
                    group_depth: above.group_depth.filter(|_| is_same),
                    ..Self::default()
                }
            }
        }

        impl LinePatch for $patch {
            fn without_fields_of(&self, other: &Self) -> Self {
                Self {
                    $($field: self.$field.clone().filter(|_| other.$field.is_none())),*
                }
            }
        }

        impl LineSettings for $settings {
            type Patch = $patch;

            fn change(&mut self, patch: &$patch) -> $patch {
                $patch {
                    $($field: replace_if_new(&mut self.$field, patch.$field.as_ref())),*
                }
            }

            fn to_patch(&self) -> $patch {
                $patch {
                    $($field: Some(self.$field.clone())),*
                }
            }

            /// Excel hides and collapses no line that somebody inserts.
            fn for_inserted_line(&self) -> Self {
                Self {
                    is_hidden: false,
                    has_collapsed_group: false,
                    ..self.clone()
                }
            }
        }

        impl GroupedLine for $settings {
            fn depth(&self) -> u8 {
                self.group_depth.map_or(0, GroupDepth::get)
            }

            fn is_hidden(&self) -> bool {
                self.is_hidden
            }

            fn has_mark(&self) -> bool {
                self.has_collapsed_group
            }

            fn changes_groups(patch: &$patch) -> bool {
                patch.is_hidden.is_some() || patch.group_depth.is_some()
            }

            fn sets_mark(patch: &$patch) -> bool {
                patch.has_collapsed_group.is_some()
            }

            fn with_mark(patch: $patch, has_mark: bool) -> $patch {
                $patch {
                    has_collapsed_group: Some(has_mark),
                    ..patch
                }
            }
        }
    };
}

line_settings! {
    Axis::Row, RowSettings, RowPatch {
        height: Option<RowHeight> = "height",
        is_hidden: bool = "isHidden",
        group_depth: Option<GroupDepth> = "groupDepth",
        /// The group next to this row, which the row sums up, is collapsed.
        has_collapsed_group: bool = "hasCollapsedGroup",
        /// What cells without a format of their own look like, before that of their column.
        /// `None` leaves them their column's, and an empty format is the plain one.
        format: Option<Box<Style>> = "format",
    }
}

line_settings! {
    Axis::Column, ColumnSettings, ColumnPatch {
        width: Option<WidthInDigits> = "width",
        /// The width grows with the numbers in the column.
        width_fits_numbers: bool = "widthFitsNumbers",
        is_hidden: bool = "isHidden",
        group_depth: Option<GroupDepth> = "groupDepth",
        /// The group next to this column, which the column sums up, is collapsed.
        has_collapsed_group: bool = "hasCollapsedGroup",
        /// What cells without a format of their own look like. `None` leaves them the
        /// workbook's plain style, and an empty format stays empty when that changes.
        format: Option<Box<Style>> = "format",
        /// How typed numbers and dates read here, such as `de-DE`; US English without one.
        number_locale: Option<String> = "numberLocale",
    }
}

/// Returns the value from before, or `None` when nothing changes.
fn replace_if_new<T: Clone + PartialEq>(value: &mut T, new_value: Option<&T>) -> Option<T> {
    let different = new_value.filter(|&one| one != value)?;
    Some(std::mem::replace(value, different.clone()))
}
