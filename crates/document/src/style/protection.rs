use crate::record::record;

record! {
    /// What a protected sheet does with the cell. A cell without a style is
    /// locked.
    #[derive(Default)]
    CellProtection {
        locked: Option<bool> = "locked",
        formula_hidden: Option<bool> = "formulaHidden",
    }
}
