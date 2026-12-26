use super::{DistinctElements, OpenTag};
use crate::xml::escaped_text::CellText;

#[test]
fn elements_end_by_themselves_and_escape_their_values() {
    let mut xml = String::new();
    let mut names = OpenTag::new(&mut xml, "names").content();
    names
        .child("name")
        .attribute("of", "a<\"b\"")
        .attribute("id", 2_u32);
    names
        .child("name")
        .attribute("of", CellText("a\tb"))
        .text(CellText("a\tb&"));
    names.child("none").content();
    names.end();

    assert_eq!(
        xml,
        "<names><name of=\"a&lt;&quot;b&quot;\" id=\"2\"/>\
         <name of=\"a_x0009_b\">a&#9;b&amp;</name><none/></names>"
    );
}

#[test]
fn an_element_can_end_after_its_start_has_left_the_memory() {
    let mut xml = String::new();
    let left_open = OpenTag::new(&mut xml, "sheet").content().leave_open();
    assert_eq!(xml, "<sheet>");

    xml.clear();
    left_open.resume(&mut xml).child("table");
    assert_eq!(xml, "<table/></sheet>");
}

#[test]
fn equal_elements_share_a_place() {
    let mut fonts = DistinctElements::new("font");
    let places = ["Arial", "Calibri", "Arial"].map(|name| {
        fonts.place_of(|font| {
            font.attribute("name", name);
        })
    });
    assert_eq!(places, [0, 1, 0]);

    let mut xml = String::new();
    fonts.write_into(OpenTag::new(&mut xml, "fonts"));
    assert_eq!(
        xml,
        "<fonts count=\"2\"><font name=\"Arial\"/><font name=\"Calibri\"/></fonts>"
    );
}
