use sheetwrite_base::number_conversion::excel_integer;
use sheetwrite_base::JsonKind;

use crate::record::{choice, whole_number, write_number, write_string};
use crate::record::{Fields, Input, ObjectWriter, Record};

/// A colour as the file has it. Turned into red, green and blue, it would stop
/// following the theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    /// The window's text or background colour, by where it is used.
    Automatic,
    Indexed {
        color: PaletteIndex,
        tint: Tint,
    },
    Rgb {
        color: Rgb,
        tint: Tint,
    },
    Theme {
        color: ThemeColor,
        tint: Tint,
    },
}

impl Record for Color {
    /// `"#4472c4"`, or an object that says where the color comes from.
    fn read(input: &mut Input<'_, '_>) -> Self {
        if input.kind() == Some(JsonKind::String) {
            return Self::Rgb {
                color: Rgb::read(input),
                tint: Tint::NONE,
            };
        }

        let fields = Fields::open(input, &["automatic", "indexed", "rgb", "theme", "tint"]);
        let is_automatic: bool = fields.field("automatic");
        let indexed: Option<PaletteIndex> = fields.field("indexed");
        let rgb: Option<Rgb> = fields.field("rgb");
        let theme: Option<ThemeColor> = fields.field("theme");
        let tint: Tint = fields.field("tint");

        let color = match (is_automatic, indexed, rgb, theme) {
            (true, None, None, None) if tint == Tint::NONE => Some(Self::Automatic),
            (false, Some(color), None, None) => Some(Self::Indexed { color, tint }),
            (false, None, Some(color), None) => Some(Self::Rgb { color, tint }),
            (false, None, None, Some(color)) => Some(Self::Theme { color, tint }),
            _ => None,
        };

        input.checked(color, || Self::Automatic)
    }

    fn write(&self, out: &mut String) {
        if let Self::Rgb {
            color,
            tint: Tint::NONE,
        } = self
        {
            color.write(out);
            return;
        }

        let mut object = ObjectWriter::open(out);
        match self {
            Self::Automatic => object.field("automatic", &true),
            Self::Indexed { color, tint } => {
                object.field("indexed", color);
                object.field("tint", tint);
            }
            Self::Rgb { color, tint } => {
                object.field("rgb", color);
                object.field("tint", tint);
            }
            Self::Theme { color, tint } => {
                object.field("theme", color);
                object.field("tint", tint);
            }
        }

        object.close();
    }

    #[cfg(test)]
    fn typescript(types: &mut crate::record::TypeScript) -> String {
        types.union("Color", |own| {
            let tinted = |name: &str, color: &str| {
                format!("{{ readonly {name}: {color}; readonly tint?: number }}")
            };
            vec![
                Rgb::typescript(own),
                "{ readonly automatic: true }".to_owned(),
                tinted("indexed", &PaletteIndex::typescript(own)),
                tinted("rgb", &Rgb::typescript(own)),
                tinted("theme", &ThemeColor::typescript(own)),
            ]
        })
    }
}

whole_number! {
    /// 0 to 63 are the workbook's palette, 64 and more Windows' own colours.
    PaletteIndex(u8), 0..=81
}

choice! {
    ThemeColor {
        Background1 = "background1",
        Text1 = "text1",
        Background2 = "background2",
        Text2 = "text2",
        Accent1 = "accent1",
        Accent2 = "accent2",
        Accent3 = "accent3",
        Accent4 = "accent4",
        Accent5 = "accent5",
        Accent6 = "accent6",
        Hyperlink = "hyperlink",
        FollowedHyperlink = "followedHyperlink",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl Rgb {
    pub(super) const BLACK: Self = Self {
        red: 0,
        green: 0,
        blue: 0,
    };

    /// Reads `#4472c4`.
    #[must_use]
    pub fn from_hex(text: &str) -> Option<Self> {
        let digits = text.strip_prefix('#')?;
        let is_hex = digits.len() == 6 && digits.bytes().all(|byte| byte.is_ascii_hexdigit());
        if !is_hex {
            return None;
        }

        let [_, red, green, blue] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
        Some(Self { red, green, blue })
    }
}

impl Record for Rgb {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let text = input.string();
        input.checked(Self::from_hex(&text), || Self::BLACK)
    }

    fn write(&self, out: &mut String) {
        let Self { red, green, blue } = self;
        write_string(out, &format!("#{red:02x}{green:02x}{blue:02x}"));
    }

    #[cfg(test)]
    fn typescript(_types: &mut crate::record::TypeScript) -> String {
        "`#${string}`".to_owned()
    }
}

/// How much lighter or darker a colour is, in the steps Excel stores: 32,767
/// is white, -32,767 black.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tint(i16);

impl Tint {
    pub const NONE: Self = Self(0);
    const STEPS: f64 = 32_767.0;

    /// The step at `fraction`, or the next one towards zero, as Excel does it.
    /// -1 is black, 1 white.
    #[must_use]
    pub fn from_fraction(fraction: f64) -> Option<Self> {
        if !(-1.0..=1.0).contains(&fraction) {
            return None;
        }

        let steps = excel_integer(fraction * Self::STEPS).ok()?;
        i16::try_from(steps).ok().map(Self)
    }

    #[must_use]
    pub fn fraction(self) -> f64 {
        f64::from(self.0) / Self::STEPS
    }
}

impl Record for Tint {
    const CAN_BE_LEFT_OUT: bool = true;

    fn read(input: &mut Input<'_, '_>) -> Self {
        if input.is_null() {
            return Self::NONE;
        }

        let fraction = input.number();
        input.checked(Self::from_fraction(fraction), || Self::NONE)
    }

    fn write(&self, out: &mut String) {
        write_number(out, self.fraction());
    }

    fn is_left_out(&self) -> bool {
        *self == Self::NONE
    }
}
