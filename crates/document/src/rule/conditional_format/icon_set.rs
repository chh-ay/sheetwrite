use sheetwrite_base::number::number_conversion::usize_from_u32;

use super::threshold::Threshold;
use crate::cells::formula::FormulaChange;
use crate::record::{choice, record, write_list, Fields, Input, ObjectWriter, Record};

const BAND_COUNT_MAX: usize = 5;

choice! {
    /// Excel's names. A set holds as many icons as its first digit says.
    IconSetName {
        ThreeArrows = "3Arrows",
        ThreeGrayArrows = "3ArrowsGray",
        ThreeFlags = "3Flags",
        ThreeTrafficLights = "3TrafficLights1",
        ThreeRimmedTrafficLights = "3TrafficLights2",
        ThreeSigns = "3Signs",
        ThreeCircledSymbols = "3Symbols",
        ThreeSymbols = "3Symbols2",
        ThreeStars = "3Stars",
        ThreeTriangles = "3Triangles",
        FourArrows = "4Arrows",
        FourGrayArrows = "4ArrowsGray",
        FourRedToBlack = "4RedToBlack",
        FourRatings = "4Rating",
        FourTrafficLights = "4TrafficLights",
        FiveArrows = "5Arrows",
        FiveGrayArrows = "5ArrowsGray",
        FiveRatings = "5Rating",
        FiveQuarters = "5Quarters",
        FiveBoxes = "5Boxes",
    }
}

impl IconSetName {
    fn icon_count(self) -> usize {
        let digit = self.word().chars().next();
        digit
            .and_then(|count| count.to_digit(10))
            .map_or(0, usize_from_u32)
    }
}

/// One icon of a set, or no icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Empty,
    /// Position 0 is the icon for the lowest numbers.
    OfSet {
        set: IconSetName,
        position: u8,
    },
}

impl Record for Icon {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["empty", "set", "position"]);
        let is_empty: bool = fields.field("empty");
        let set: Option<IconSetName> = fields.field("set");
        let position: Option<u8> = fields.field("position");

        let icon = match (is_empty, set, position) {
            (true, None, None) => Some(Self::Empty),
            (false, Some(name), Some(place)) => {
                let is_in_set = usize::from(place) < name.icon_count();
                is_in_set.then_some(Self::OfSet {
                    set: name,
                    position: place,
                })
            }
            _ => None,
        };

        input.checked(icon, || Self::Empty)
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        match self {
            Self::Empty => object.field("empty", &true),
            Self::OfSet { set, position } => {
                object.field("set", set);
                object.field("position", position);
            }
        }

        object.close();
    }
}

record! {
    /// The numbers from its threshold up to the next one. The first band also
    /// takes every number below its threshold.
    IconBand {
        threshold: Threshold = "from",
        /// A number equal to the threshold belongs to the band below.
        excludes_threshold: bool = "excludeEqual",
        /// `None` is the icon that the set has for the band.
        icon: Option<Icon> = "icon",
    }
}

/// An icon in each cell with a number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconSet {
    set: IconSetName,
    bands: Vec<IconBand>,
    /// The lowest numbers get the last icon.
    pub is_reversed: bool,
    pub hides_value: bool,
}

impl IconSet {
    /// `None` unless there is one band for each icon of the set. The lowest band
    /// comes first.
    #[must_use]
    pub fn new(set: IconSetName, bands: Vec<IconBand>) -> Option<Self> {
        (bands.len() == set.icon_count()).then_some(Self {
            set,
            bands,
            is_reversed: false,
            hides_value: false,
        })
    }

    #[must_use]
    pub const fn set(&self) -> IconSetName {
        self.set
    }

    #[must_use]
    pub fn bands(&self) -> &[IconBand] {
        &self.bands
    }

    pub(super) fn with_formulas(&self, change: &mut FormulaChange<'_>) -> Self {
        let bands = self.bands.iter().map(|band| IconBand {
            threshold: band.threshold.with_formula(change),
            ..band.clone()
        });

        Self {
            bands: bands.collect(),
            ..*self
        }
    }
}

impl Record for IconSet {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["set", "bands", "reverse", "hideValue"]);
        let set = fields.field("set");
        let IconBands(bands) = fields.field("bands");
        let icons = input.checked(Self::new(set, bands), || Self {
            set,
            bands: Vec::new(),
            is_reversed: false,
            hides_value: false,
        });

        Self {
            is_reversed: fields.field("reverse"),
            hides_value: fields.field("hideValue"),
            ..icons
        }
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        object.field("set", &self.set);
        object.field("bands", &IconBands(self.bands.clone()));
        object.field("reverse", &self.is_reversed);
        object.field("hideValue", &self.hides_value);
        object.close();
    }
}

struct IconBands(Vec<IconBand>);

impl Record for IconBands {
    fn read(input: &mut Input<'_, '_>) -> Self {
        Self(input.list(BAND_COUNT_MAX))
    }

    fn write(&self, out: &mut String) {
        write_list(out, &self.0);
    }
}
