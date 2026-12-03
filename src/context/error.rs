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
        }
    }
}

impl Error for ContextError {}
