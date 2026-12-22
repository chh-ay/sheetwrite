use sheetwrite_base::Area;

use crate::ids::SheetId;
use crate::record::record;

record! {
    SheetArea {
        sheet_id: SheetId = "sheetId",
        area: Area = "area",
    }
}
