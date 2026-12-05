use std::sync::{Arc, Mutex};

use super::super::context_storage::RoutineContext;
use super::super::id::RoutineId;
use super::{Routine, RoutineInner, RoutineLifecycle};
use crate::routine::{RoutineError, RoutineMetadata};
use crate::stack::{StackBackend, StackManager};

impl Routine {
    /// Allocates a routine through the shared Go-inspired production backend.
    ///
    /// Clones of the supplied StackManager share one lazily initialized
    /// Go-inspired allocator, including its pools and worker-local caches.
    /// Fixed remains available only through explicit `StackBackend::fixed`
    /// selection and `Routine::new_with_backend`.
    ///
    /// # Errors
    ///
    /// Returns an error if the identifier cannot be allocated or the stack
    /// manager cannot reserve a stack.
    pub fn new(
        stack_manager: &StackManager,
        metadata: RoutineMetadata,
    ) -> Result<Self, RoutineError> {
        let backend = stack_manager.production_backend()?;
        Self::new_with_backend(&backend, metadata)
    }

    /// Allocates a routine using an explicitly shared production backend.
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
                context_transfer_active: std::sync::atomic::AtomicBool::new(false),
                wake_notifier: Mutex::new(None),
            }),
        })
    }
}
