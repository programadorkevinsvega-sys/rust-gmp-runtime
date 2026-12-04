use std::sync::{Arc, Mutex};

use super::id::RoutineId;
use super::super::context_storage::RoutineContext;
use super::id::RoutineId;
use super::{Routine, RoutineInner, RoutineLifecycle};
use crate::routine::{RoutineError, RoutineMetadata};
use crate::stack::{StackBackend, StackManager};

impl Routine {
    /// Allocates a routine through the legacy Fixed Stack compatibility path.
    ///
    /// New production code should create one `StackBackend::production` backend
    /// for the runtime lifetime and use `Routine::new_production` so Go-inspired
    /// caches and pools are shared across routines.
    ///
    /// # Errors
    ///
    /// Returns an error if the identifier cannot be allocated or the stack
    /// manager cannot reserve a stack.
    pub fn new(
        stack_manager: &StackManager,
        metadata: RoutineMetadata,
    ) -> Result<Self, RoutineError> {
        Self::new_with_backend(&StackBackend::fixed(stack_manager.clone()), metadata)
    }

    /// Allocates a routine using the production backend.
    ///
    /// Pass the same backend instance to all routines in a runtime. This keeps
    /// Go-inspired's manager, global pool, metrics, and per-thread caches shared.
    ///
    /// # Errors
    ///
    /// Returns an error if the identifier cannot be allocated, the selected
    /// backend cannot reserve a stack, or the context bounds are invalid.
    pub fn new_production(
        backend: &StackBackend,
        metadata: RoutineMetadata,
    ) -> Result<Self, RoutineError> {
        Self::new_with_backend(backend, metadata)
    }

    /// Allocates a routine using the selected stack backend.
    ///
    /// This preserves the same routine lifecycle and execution context for
    /// both Fixed and Go-inspired stack allocators.
    ///
    /// # Errors
    ///
    /// Returns an error if the identifier cannot be allocated, the selected
    /// backend cannot reserve a stack, or the context bounds are invalid.
    pub fn new_with_backend(
        backend: &StackBackend,
        metadata: RoutineMetadata,
    ) -> Result<Self, RoutineError> {
        let id = RoutineId::allocate()?;
        let stack = backend.allocate()?;
        let context = RoutineContext::new(stack.bounds())?;
        Ok(Self {
            inner: Arc::new(RoutineInner {
                id,
                metadata,
                stack: Mutex::new(stack),
                context: Mutex::new(context),
                lifecycle: Mutex::new(RoutineLifecycle::new()),
            }),
        })
    }

}
