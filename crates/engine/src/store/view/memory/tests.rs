use super::{ViewMemory, FORMATS_MAX, NUMBERS_MAX};
use crate::eval::number_locale::{NumberLocale, NumberLocales};

fn german() -> NumberLocale {
    NumberLocales::default().get("de-DE").unwrap().clone()
}

#[test]
fn a_known_number_has_the_text_of_its_own_format_and_locale() {
    let german = german();
    let us = NumberLocale::us();
    let cases = [
        ("", us, "-1234.5", 0),
        ("", &german, "-1234,5", 0),
        ("0.0%;[Red]-0%", us, "-123450%", 3),
        ("#,##0.00", us, "-1,234.50", 0),
        ("#,##0.00", &german, "-1.234,50", 0),
    ];

    let mut memory = ViewMemory::default();
    for _ in 0..2 {
        for (code, locale, text, color) in cases {
            let format = memory.format(code, locale);
            assert_eq!(memory.shown_number(-1234.5, format), (text, color));
        }
    }
}

#[test]
fn a_full_memory_is_emptied_unless_the_view_needs_it_all() {
    let mut memory = ViewMemory::default();
    let general = memory.format("", NumberLocale::us());
    for number in 0..=NUMBERS_MAX {
        memory.shown_number(crate::convert::f64_from_usize(number), general);
    }

    memory.make_room(NUMBERS_MAX);
    assert_eq!(memory.numbers.len(), NUMBERS_MAX + 1);
    memory.make_room(1_000);
    assert_eq!(memory.numbers.len(), 0);

    for digits in 0..=FORMATS_MAX {
        memory.format(&format!("0;-0;\"{digits}\""), NumberLocale::us());
    }
    memory.make_room(1);
    assert_eq!(memory.formats.len(), 0);
}
