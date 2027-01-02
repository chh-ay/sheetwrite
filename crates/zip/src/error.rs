pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Without a sentence for people: the caller knows what kind of file it reads.
#[expect(
    variant_size_differences,
    reason = "an error ends the work on a file, so nobody holds many"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Io(std::io::ErrorKind),
    Fault(ZipFault),
    /// More inflated bytes than [`crate::Limits`] allows.
    TooLarge(Excess),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZipFault {
    NotAnArchive,
    Truncated,
    /// It needs ZIP64 or spans disks.
    Unsupported,
    /// An entry is encrypted, or compressed in an unknown way.
    Method,
    /// An entry has a name that is too long or there twice.
    Name,
    /// The records contradict each other.
    Header,
    Deflate,
    Size,
    Checksum,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Excess {
    pub max: u64,
    pub actual: u64,
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.kind())
    }
}

impl From<ZipFault> for Error {
    fn from(fault: ZipFault) -> Self {
        Self::Fault(fault)
    }
}

impl From<Excess> for Error {
    fn from(excess: Excess) -> Self {
        Self::TooLarge(excess)
    }
}
