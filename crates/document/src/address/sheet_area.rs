use sheetwrite_base::place::Area;

use crate::document::ids::SheetId;
use crate::record::record;

record! {
    SheetArea {
        sheet_id: SheetId = "sheetId",
        area: Area = "area",
    }
}
