//! The kernel-wide error type. Driver, filesystem and loader paths return it instead of
//! panicking.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KernelError {
    /// A device or core did not answer in the allotted time.
    Timeout,
    /// The device reported a transfer or media error.
    Io,
    /// A bus target did not acknowledge.
    Nack,
    NotFound,
    AlreadyExists,
    InvalidArgument,
    /// Recognised, but not implemented or not possible on this hardware.
    Unsupported,
    NoSpace,
    NoMemory,
    /// On-disk or on-wire data contradicts its own format.
    Corrupt,
    NotDirectory,
    IsDirectory,
    BadDescriptor,
    TooManyOpen,
    Busy,
    BadFormat,
    PermissionDenied,
    Protocol,
    /// A user pointer does not refer to memory the process may access that way.
    BadAddress,
}

pub type Result<T> = core::result::Result<T, KernelError>;

impl KernelError {
    /// The closest Linux errno value, used as the negated syscall return.
    pub fn errno(self) -> i64 {
        use KernelError::*;
        match self {
            Timeout => 110,
            Io => 5,
            Nack => 121,
            NotFound => 2,
            AlreadyExists => 17,
            InvalidArgument => 22,
            Unsupported => 38,
            NoSpace => 28,
            NoMemory => 12,
            Corrupt => 117,
            NotDirectory => 20,
            IsDirectory => 21,
            BadDescriptor => 9,
            TooManyOpen => 24,
            Busy => 16,
            BadFormat => 8,
            PermissionDenied => 13,
            Protocol => 71,
            BadAddress => 14,
        }
    }

    /// Value placed in the return register of a failed syscall.
    pub fn syscall_return(self) -> u64 {
        (-self.errno()) as u64
    }
}
