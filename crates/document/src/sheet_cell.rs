use sheetwrite_base::CellPos;

use crate::ids::SheetId;
use crate::record::record;

record! {
    SheetCell {
        sheet_id: SheetId = "sheetId",
        cell: CellPos = "cell",
    }
}
