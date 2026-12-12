use std::collections::TryReserveError;
use std::error::Error;
use std::fmt;

/// Failure while configuring or binding a Processor resource.
#[derive(Debug)]
pub enum ProcessorError {
    /// A Processor pool cannot contain zero Processors.
    EmptyPool,
    /// The operating system could not report available logical parallelism.
    ParallelismUnavailable(std::io::Error),
    /// Pool storage could not reserve the requested capacity.
    Allocation(TryReserveError),
    /// The Processor is already associated with a thread.
    AlreadyOwned,
    /// The current thread does not own this Processor.
    NotOwner,
    /// The Processor state lock was poisoned.
    LockPoisoned(String),
}

impl fmt::Display for ProcessorError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyPool => formatter.write_str("Processor pool must not be empty"),
            Self::ParallelismUnavailable(error) => {
                write!(
                    formatter,
                    "could not determine available parallelism: {error}"
                )
            }
            Self::Allocation(error) => {
                write!(
                    formatter,
                    "could not allocate Processor pool storage: {error}"
                )
            }
            Self::AlreadyOwned => formatter.write_str("Processor is already bound"),
            Self::NotOwner => formatter.write_str("current thread does not own the Processor"),
            Self::LockPoisoned(message) => {
                write!(formatter, "Processor state lock was poisoned: {message}")
            }
        }
    }
}

impl Error for ProcessorError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::ParallelismUnavailable(error) => Some(error),
            Self::Allocation(error) => Some(error),
            Self::EmptyPool | Self::AlreadyOwned | Self::NotOwner | Self::LockPoisoned(_) => None,
        }
    }
}
