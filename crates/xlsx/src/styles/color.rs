use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_document::{Color, PaletteIndex, Rgb, ThemeColor, Tint};

use crate::error::Result;
use crate::input::Input;
use crate::number::{parse_flag, parse_index, parse_number};
use crate::problem::Problems;
use crate::spreadsheet::check_root;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

/// As the file numbers them. The theme part itself has the first four in another order.
const THEME_COLORS: [ThemeColor; 12] = [
    ThemeColor::Background1,
    ThemeColor::Text1,
    ThemeColor::Background2,
    ThemeColor::Text2,
    ThemeColor::Accent1,
    ThemeColor::Accent2,
    ThemeColor::Accent3,
    ThemeColor::Accent4,
    ThemeColor::Accent5,
    ThemeColor::Accent6,
    ThemeColor::Hyperlink,
    ThemeColor::FollowedHyperlink,
];

const PALETTE_COLORS_MAX: usize = 64;

/// The colours a workbook has in place of Excel's numbered ones; most have none. The document has
/// no place for them, so a colour that uses one becomes that colour.
#[derive(Debug, Default)]
pub(crate) struct Palette(Vec<Option<Rgb>>);

impl Palette {
    /// Reads the styles part for its palette alone, which comes after the formats that use it.
    pub(crate) fn read(mut xml: XmlReader<impl Input>) -> Result<Self> {
        check_root(&mut xml, b"styleSheet")?;

        let mut palette = Self::default();
        loop {
            match xml.next_token()? {
                Token::Start(tag) => match tag.local_name() {
                    b"colors" | b"indexedColors" => {}
                    b"rgbColor" if palette.0.len() < PALETTE_COLORS_MAX => {
                        let written = tag.attribute(b"rgb");
                        palette
                            .0
                            .push(written.and_then(|value| parse_rgb(value.bytes())));
                    }
                    _ => xml.skip_element()?,
                },
                Token::Finish => return Ok(palette),
                Token::End | Token::Text(_) => {}
            }
        }
    }

    /// Reads the `<color>` in the open element, up to that element's end tag.
    pub(super) fn read_color(
        &self,
        xml: &mut XmlReader<impl Input>,
        problems: &mut Problems,
    ) -> Result<Option<Color>> {
        let mut color = None;
        loop {
            match xml.next_token()? {
                Token::Start(tag) if tag.local_name() == b"color" => {
                    color = problems.known(self.parse_color(tag));
                    xml.skip_element()?;
                }
                Token::Start(_) => xml.skip_element()?,
                Token::End | Token::Finish => return Ok(color),
                Token::Text(_) => {}
            }
        }
    }

    /// Where a colour is written in more than one way, Excel takes the theme's first, then `rgb`.
    pub(super) fn parse_color(&self, tag: StartTag<'_>) -> Option<Color> {
        let index = |name: &[u8]| parse_index(tag.attribute(name)?.bytes());
        let tint = tag
            .attribute(b"tint")
            .and_then(|value| Tint::from_fraction(parse_number(value.bytes())?))
            .unwrap_or(Tint::NONE);

        if let Some(theme) = index(b"theme") {
            let color = *THEME_COLORS.get(usize_from_u32(theme))?;
            return Some(Color::Theme { color, tint });
        }

        if let Some(written) = tag.attribute(b"rgb") {
            let color = parse_rgb(written.bytes())?;
            return Some(Color::Rgb { color, tint });
        }

        if let Some(number) = index(b"indexed") {
            if let Some(Some(color)) = self.0.get(usize_from_u32(number)).copied() {
                return Some(Color::Rgb { color, tint });
            }

            let color = PaletteIndex::new(u8::try_from(number).ok()?)?;
            return Some(Color::Indexed { color, tint });
        }

        let is_automatic = parse_flag(tag.attribute(b"auto")?.bytes());
        is_automatic.then_some(Color::Automatic)
    }
}

/// `FF4472C4` or `4472C4`. Excel has no transparent colours and ignores the first two digits.
fn parse_rgb(text: &[u8]) -> Option<Rgb> {
    let is_hex = matches!(text.len(), 6 | 8) && text.iter().all(u8::is_ascii_hexdigit);
    if !is_hex {
        return None;
    }

    let digits = std::str::from_utf8(text).ok()?;
    let [_, red, green, blue] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some(Rgb { red, green, blue })
}
