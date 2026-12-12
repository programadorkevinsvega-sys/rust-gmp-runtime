use std::error::Error;
use std::fmt;

/// Failure while preparing or transferring a machine context.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum ContextError {
    /// The usable stack interval is empty or inverted.
    InvalidStackBounds,
    /// The usable stack cannot satisfy the initial ABI layout.
    InsufficientStack,
    /// No context-switch backend exists for this target.
    #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
    UnsupportedArchitecture,
    /// A terminal resumable context was submitted again.
    ContextAlreadyFinished,
    /// The first resume did not provide an entry closure.
    MissingInitialEntry,
    /// The first resume did not provide an initial stack pointer.
    MissingInitialContext,
    /// A later resume attempted to replace the original entry or stack.
    UnexpectedResumeInitialization,
    /// The context returned to its worker without yielding or completing.
    MissingResumeOutcome,
    /// A yield was attempted outside an active resumable routine.
    NoCurrentRoutine,
    /// A worker attempted to enter a nested resumable context.
    NestedContextResume,
    /// The active execution permit could not be transitioned for a yield.
    YieldTransition(String),
}

impl fmt::Display for ContextError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidStackBounds => {
                formatter.write_str("context stack bounds are empty or inverted")
            }
            Self::InsufficientStack => {
                formatter.write_str("context stack is too small for the initial ABI layout")
            }
            #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
            Self::UnsupportedArchitecture => {
                formatter.write_str("context switching is unsupported on this target")
            }
            Self::ContextAlreadyFinished => {
                formatter.write_str("a completed context cannot be resumed")
            }
            Self::MissingInitialEntry => {
                formatter.write_str("the initial context transfer requires an entry closure")
            }
            Self::MissingInitialContext => {
                formatter.write_str("the initial context transfer requires a stack pointer")
            }
            Self::UnexpectedResumeInitialization => {
                formatter.write_str("a resumed context cannot be reinitialized")
            }
            Self::MissingResumeOutcome => {
                formatter.write_str("context transfer returned without a yield or completion")
            }
            Self::NoCurrentRoutine => {
                formatter.write_str("no resumable routine is active on this worker")
            }
            Self::NestedContextResume => {
                formatter.write_str("a worker cannot enter a nested resumable context")
            }
            Self::YieldTransition(message) => {
                write!(formatter, "cooperative yield failed: {message}")
            }
        }
    }
}

impl Error for ContextError {}
