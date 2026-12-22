/// How far a file may expand. An archive that passes the limit is refused before anything in it is
/// inflated. How well a single part compresses says nothing: ordinary workbooks with the same long
/// text in many cells reach the best that Deflate can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Inflated bytes of all parts together.
    pub inflated_bytes_max: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            inflated_bytes_max: 512 * 1024 * 1024,
        }
    }
}
