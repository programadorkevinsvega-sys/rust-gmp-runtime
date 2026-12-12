use std::error::Error;
use std::fmt;

use super::{RoutineError, RoutineRunError};

impl fmt::Display for RoutineError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Identifier(error) => write!(formatter, "could not allocate routine id: {error}"),
            Self::Stack(error) => write!(formatter, "could not allocate routine stack: {error}"),
            Self::UnsupportedStackBackend => formatter.write_str("Fixed Stack is not available to runtime routines; use the standalone allocator benchmark API"),
            Self::StateLockPoisoned { message } => {
                write!(formatter, "routine lifecycle lock was poisoned: {message}")
            }
            Self::StackLockPoisoned { message } => {
                write!(formatter, "routine stack lock was poisoned: {message}")
            }
            Self::ContextLockPoisoned { message } => {
                write!(formatter, "routine context lock was poisoned: {message}")
            }
            Self::InvalidContextStackBound { value } => {
                write!(formatter, "invalid routine context stack bound {value}")
            }
            Self::InvalidContextStackBounds => {
                formatter.write_str("routine context stack bounds are empty or inverted")
            }
            Self::InsufficientContextStack => {
                formatter.write_str("routine stack is too small for the initial ABI context")
            }
            Self::UnsupportedContextArchitecture => {
                formatter.write_str("context switching is unsupported on this target")
            }
            Self::ContextTransfer { message } => {
                write!(formatter, "routine context transfer failed: {message}")
            }
            Self::ExecutionPermitMismatch => {
                formatter.write_str("execution permit belongs to a different routine")
            }
            Self::ContextAlreadyStarted => {
                formatter.write_str("routine context has already been started")
            }
            Self::ContextUnavailableWhileRunning => {
                formatter.write_str("routine context cannot be inspected while it is running")
            }
            Self::SchedulingCounterOverflow => {
                formatter.write_str("routine scheduling counter overflowed")
            }
            Self::InvalidTransition { current, requested } => {
                write!(
                    formatter,
                    "invalid routine transition from {current:?} to {requested:?}"
                )
            }
        }
    }
}

impl Error for RoutineError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Identifier(error) => Some(error),
            Self::Stack(error) => Some(error),
            Self::UnsupportedStackBackend
            | Self::StateLockPoisoned { .. }
            | Self::StackLockPoisoned { .. }
            | Self::ContextLockPoisoned { .. }
            | Self::InvalidContextStackBound { .. }
            | Self::InvalidContextStackBounds
            | Self::InsufficientContextStack
            | Self::UnsupportedContextArchitecture
            | Self::ContextTransfer { .. }
            | Self::ExecutionPermitMismatch
            | Self::ContextAlreadyStarted
            | Self::ContextUnavailableWhileRunning
            | Self::SchedulingCounterOverflow
            | Self::InvalidTransition { .. } => None,
        }
    }
}

impl fmt::Debug for RoutineRunError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Runtime(error) => formatter.debug_tuple("Runtime").field(error).finish(),
            Self::Panicked(_) => formatter.write_str("Panicked(..)"),
        }
    }
}

impl fmt::Display for RoutineRunError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Runtime(error) => write!(formatter, "routine runtime failure: {error}"),
            Self::Panicked(_) => formatter.write_str("routine panicked"),
        }
    }
}

impl Error for RoutineRunError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Runtime(error) => Some(error),
            Self::Panicked(_) => None,
        }
    }
}
