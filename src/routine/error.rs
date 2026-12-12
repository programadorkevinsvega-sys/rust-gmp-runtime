use super::id::RoutineIdError;
use super::state::RoutineState;
use crate::context::ContextError;
use crate::stack::StackError;

#[path = "error/display.rs"]
mod display;

/// Failure while creating or advancing a routine's lifecycle.
#[derive(Debug)]
pub enum RoutineError {
    /// The process-wide routine identifier space is exhausted.
    Identifier(RoutineIdError),
    /// Stack allocation or configuration failed.
    Stack(StackError),
    /// Fixed Stack is restricted to standalone allocator benchmarks and cannot create runtime routines.
    UnsupportedStackBackend,
    /// The routine lifecycle lock was poisoned by a panic.
    StateLockPoisoned {
        /// Description of the panic that poisoned the lock.
        message: String,
    },
    /// The routine stack lock was poisoned by a panic.
    StackLockPoisoned {
        /// Description of the panic that poisoned the lock.
        message: String,
    },
    /// The routine context lock was poisoned by a panic.
    ContextLockPoisoned {
        /// Description of the panic that poisoned the lock.
        message: String,
    },
    /// The stack upper bound cannot represent a nonzero address.
    InvalidContextStackBound {
        /// Invalid address value.
        value: usize,
    },
    /// The stack bounds are inverted or empty.
    InvalidContextStackBounds,
    /// The usable stack cannot satisfy the initial ABI stack layout.
    InsufficientContextStack,
    /// Context switching is unavailable on the current operating system/CPU.
    UnsupportedContextArchitecture,
    /// A context transfer failed its internal state or ownership contract.
    ContextTransfer {
        /// Internal context failure details.
        message: String,
    },
    /// The supplied execution capability belongs to a different routine.
    ExecutionPermitMismatch,
    /// A routine context has already been initialized and cannot be restarted.
    ContextAlreadyStarted,
    /// Context details are unavailable while the routine is executing.
    ContextUnavailableWhileRunning,
    /// A scheduling counter cannot be incremented without wrapping.
    SchedulingCounterOverflow,
    /// The requested lifecycle transition is not permitted.
    InvalidTransition {
        /// Lifecycle state before the rejected transition.
        current: RoutineState,
        /// Lifecycle state requested by the caller.
        requested: RoutineState,
    },
}

impl From<ContextError> for RoutineError {
    fn from(error: ContextError) -> Self {
        match error {
            ContextError::InvalidStackBounds => Self::InvalidContextStackBounds,
            ContextError::InsufficientStack => Self::InsufficientContextStack,
            #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
            ContextError::UnsupportedArchitecture => Self::UnsupportedContextArchitecture,
            other => Self::ContextTransfer {
                message: other.to_string(),
            },
        }
    }
}

impl From<RoutineIdError> for RoutineError {
    fn from(error: RoutineIdError) -> Self {
        Self::Identifier(error)
    }
}

impl From<StackError> for RoutineError {
    fn from(error: StackError) -> Self {
        Self::Stack(error)
    }
}

/// Panic payload produced by a routine entry under panic = unwind.
pub type RoutinePanicPayload = Box<dyn std::any::Any + Send + 'static>;

/// Outcome error returned when a routine panics or runtime setup fails.
pub enum RoutineRunError {
    /// The runtime rejected setup before transferring control to the routine.
    Runtime(RoutineError),
    /// The routine panicked; ownership of the original payload is returned.
    Panicked(RoutinePanicPayload),
}

impl From<RoutineError> for RoutineRunError {
    fn from(error: RoutineError) -> Self {
        Self::Runtime(error)
    }
}
