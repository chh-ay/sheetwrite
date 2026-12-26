use sheetwrite_base::place::CellPos;

use crate::document::ids::SheetId;
use crate::record::record;

record! {
    SheetCell {
        sheet_id: SheetId = "sheetId",
        cell: CellPos = "cell",
    }
}
