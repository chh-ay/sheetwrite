/// How far a file may expand. An archive that passes a limit is refused before anything in it is
/// inflated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Inflated bytes of all parts together.
    pub inflated_bytes_max: u64,
    /// Inflated bytes per compressed byte of one part.
    pub compression_ratio_max: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            inflated_bytes_max: 512 * 1024 * 1024,
            compression_ratio_max: 100,
        }
    }
}
