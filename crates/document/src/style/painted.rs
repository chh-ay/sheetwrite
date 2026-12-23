//! A style as painting needs it: colors as red, green and blue, sizes in CSS pixels.
//! It only goes to the painter; nobody writes one, and nothing makes a style of it.

use sheetwrite_base::number_conversion::excel_integer;

use crate::record::record;
use crate::style::{Color, LineStyle, PaletteIndex, Rgb, ThemeColor, Tint};

record! {
    /// The colors of a workbook's theme, under the names that its file has for them.
    ThemePalette {
        text1: Rgb = "dark1",
        background1: Rgb = "light1",
        text2: Rgb = "dark2",
        background2: Rgb = "light2",
        accent1: Rgb = "accent1",
        accent2: Rgb = "accent2",
        accent3: Rgb = "accent3",
        accent4: Rgb = "accent4",
        accent5: Rgb = "accent5",
        accent6: Rgb = "accent6",
        hyperlink: Rgb = "hyperlink",
        followed_hyperlink: Rgb = "followedHyperlink",
    }
}

impl Default for ThemePalette {
    /// Excel's Office theme, for a workbook that brings none.
    fn default() -> Self {
        let color = |hex: u32| {
            let [_, red, green, blue] = hex.to_be_bytes();
            Rgb { red, green, blue }
        };

        Self {
            text1: color(0x00_0000),
            background1: color(0xff_ffff),
            text2: color(0x44_546a),
            background2: color(0xe7_e6e6),
            accent1: color(0x44_72c4),
            accent2: color(0xed_7d31),
            accent3: color(0xa5_a5a5),
            accent4: color(0xff_c000),
            accent5: color(0x5b_9bd5),
            accent6: color(0x70_ad47),
            hyperlink: color(0x05_63c1),
            followed_hyperlink: color(0x95_4f72),
        }
    }
}

/// A line as it is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaintedLine {
    pub width_in_pixels: u8,
    pub dash: PaintedDash,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintedDash {
    Solid,
    Dashed,
    Dotted,
}

impl Color {
    /// `None` for the automatic color, which the painter takes from where it is used.
    #[must_use]
    pub fn painted(self, theme: &ThemePalette) -> Option<Rgb> {
        let (plain, tint) = match self {
            Self::Automatic => return None,
            Self::Rgb { color, tint } => (color, tint),
            Self::Theme { color, tint } => (theme.color(color), tint),
            Self::Indexed { color, tint } => (palette_color(color)?, tint),
        };

        Some(plain.tinted(tint))
    }
}

impl ThemePalette {
    const fn color(&self, name: ThemeColor) -> Rgb {
        match name {
            ThemeColor::Background1 => self.background1,
            ThemeColor::Text1 => self.text1,
            ThemeColor::Background2 => self.background2,
            ThemeColor::Text2 => self.text2,
            ThemeColor::Accent1 => self.accent1,
            ThemeColor::Accent2 => self.accent2,
            ThemeColor::Accent3 => self.accent3,
            ThemeColor::Accent4 => self.accent4,
            ThemeColor::Accent5 => self.accent5,
            ThemeColor::Accent6 => self.accent6,
            ThemeColor::Hyperlink => self.hyperlink,
            ThemeColor::FollowedHyperlink => self.followed_hyperlink,
        }
    }
}

impl LineStyle {
    #[must_use]
    pub const fn painted(self) -> PaintedLine {
        let width_in_pixels = match self {
            Self::Hair
            | Self::Thin
            | Self::Dotted
            | Self::Dashed
            | Self::DashDot
            | Self::DashDotDot
            | Self::SlantDashDot => 1,
            Self::Medium
            | Self::Thick
            | Self::Double
            | Self::MediumDashed
            | Self::MediumDashDot
            | Self::MediumDashDotDot => 2,
        };
        let dash = match self {
            Self::Dashed
            | Self::DashDot
            | Self::DashDotDot
            | Self::SlantDashDot
            | Self::MediumDashed
            | Self::MediumDashDot
            | Self::MediumDashDotDot => PaintedDash::Dashed,
            Self::Dotted => PaintedDash::Dotted,
            Self::Hair | Self::Thin | Self::Medium | Self::Thick | Self::Double => {
                PaintedDash::Solid
            }
        };

        PaintedLine {
            width_in_pixels,
            dash,
        }
    }
}

/// Excel's 64 colors. The first eight are there twice. `None` for the numbers that
/// stand for the colors of the window.
fn palette_color(index: PaletteIndex) -> Option<Rgb> {
    const PALETTE: [u32; 56] = [
        0x00_0000, 0xff_ffff, 0xff_0000, 0x00_ff00, 0x00_00ff, 0xff_ff00, 0xff_00ff, 0x00_ffff,
        0x80_0000, 0x00_8000, 0x00_0080, 0x80_8000, 0x80_0080, 0x00_8080, 0xc0_c0c0, 0x80_8080,
        0x99_99ff, 0x99_3366, 0xff_ffcc, 0xcc_ffff, 0x66_0066, 0xff_8080, 0x00_66cc, 0xcc_ccff,
        0x00_0080, 0xff_00ff, 0xff_ff00, 0x00_ffff, 0x80_0080, 0x80_0000, 0x00_8080, 0x00_00ff,
        0x00_ccff, 0xcc_ffff, 0xcc_ffcc, 0xff_ff99, 0x99_ccff, 0xff_99cc, 0xcc_99ff, 0xff_cc99,
        0x33_66ff, 0x33_cccc, 0x99_cc00, 0xff_cc00, 0xff_9900, 0xff_6600, 0x66_6699, 0x96_9696,
        0x00_3366, 0x33_9966, 0x00_3300, 0x33_3300, 0x99_3300, 0x99_3366, 0x33_3399, 0x33_3333,
    ];

    let place = usize::from(index.get());
    let unique = if place < 8 { place } else { place - 8 };
    let [_, red, green, blue] = PALETTE.get(unique)?.to_be_bytes();
    Some(Rgb { red, green, blue })
}

/// Hue, saturation and lightness are whole steps of 240, as in Windows' color dialog.
const STEPS: f64 = 240.0;

impl Rgb {
    /// Lighter or darker, as Excel shows it.
    #[must_use]
    pub fn tinted(self, tint: Tint) -> Self {
        if tint == Tint::NONE {
            return self;
        }

        let [red, green, blue] =
            [self.red, self.green, self.blue].map(|channel| f64::from(channel) / 255.0);
        let (most, least) = (red.max(green).max(blue), red.min(green).min(blue));
        let spread = most - least;
        let middle = f64::midpoint(most, least);

        let (hue, saturation) = if spread == 0.0 {
            (0.0, 0.0)
        } else {
            let sixths = self.hue_in_sixths();
            let range = if middle > 0.5 {
                2.0 - most - least
            } else {
                most + least
            };
            (
                nearest(sixths / 6.0 * STEPS) / STEPS,
                nearest(spread / range * STEPS) / STEPS,
            )
        };

        let light = nearest(middle * STEPS);
        let fraction = tint.fraction();
        let changed = if fraction < 0.0 {
            light * (1.0 + fraction)
        } else {
            light.mul_add(1.0 - fraction, STEPS * fraction)
        };
        from_hue(hue, saturation, nearest(changed) / STEPS)
    }
}

impl Rgb {
    /// Red, yellow, green, cyan, blue and magenta are 0 to 5. Not for a gray, which has
    /// no hue.
    fn hue_in_sixths(self) -> f64 {
        let [red, green, blue] =
            [self.red, self.green, self.blue].map(|channel| f64::from(channel) / 255.0);
        let spread = red.max(green).max(blue) - red.min(green).min(blue);

        if self.red >= self.green && self.red >= self.blue {
            let turn = if self.green < self.blue { 6.0 } else { 0.0 };
            (green - blue) / spread + turn
        } else if self.green >= self.blue {
            (blue - red) / spread + 2.0
        } else {
            (red - green) / spread + 4.0
        }
    }
}

fn from_hue(hue: f64, saturation: f64, light: f64) -> Rgb {
    let high = if light < 0.5 {
        light * (1.0 + saturation)
    } else {
        light.mul_add(-saturation, light + saturation)
    };
    let low = 2.0f64.mul_add(light, -high);

    let channel = |offset: f64| {
        let place = (hue + offset).rem_euclid(1.0);
        let share = if place < 1.0 / 6.0 {
            (high - low) * 6.0 * place + low
        } else if place < 0.5 {
            high
        } else if place < 2.0 / 3.0 {
            (high - low) * (2.0 / 3.0 - place) * 6.0 + low
        } else {
            low
        };
        byte(share)
    };

    Rgb {
        red: channel(1.0 / 3.0),
        green: channel(0.0),
        blue: channel(-1.0 / 3.0),
    }
}

/// The nearest whole number; a half goes up.
fn nearest(number: f64) -> f64 {
    (number + 0.5).floor()
}

fn byte(share: f64) -> u8 {
    let steps = excel_integer(nearest(share.clamp(0.0, 1.0) * 255.0));
    steps
        .ok()
        .and_then(|whole| u8::try_from(whole).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
