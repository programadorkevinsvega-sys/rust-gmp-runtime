//! Selectable stack allocation backends with one runtime lease contract.

use std::fmt;

use super::{
    GoInspiredOptions, GoInspiredStack, GoInspiredStackManager, Stack, StackBounds, StackConfig,
    StackError, StackManager,
};

#[path = "backend/cache.rs"]
mod cache;
use cache::{flush_current_thread_cache, with_go_inspired_cache};

/// Selects the allocator used when a routine acquires its stack.
///
/// Both backends provide the same stable-address and guard-page contract.
/// Go-inspired is the production backend; Fixed remains available for
/// compatibility, explicit selection, and comparative measurements.
#[derive(Clone)]
pub enum StackBackend {
    /// Individually mapped stacks with one guard page per stack.
    Fixed(StackManager),
    /// Span-backed stacks with backend-owned thread-local Processor caches.
    GoInspired(GoInspiredStackManager),
}

impl StackBackend {
    /// Creates the production stack backend (Go-inspired).
    ///
    /// Keep one instance for the runtime lifetime and pass it to every routine
    /// so backend-owned per-thread caches and global pools are shared.
    /// Fixed remains available through `StackBackend::fixed`.
    ///
    /// # Errors
    ///
    /// Returns an error if the target, stack size, or allocator layout is invalid.
    pub fn production(config: StackConfig) -> Result<Self, StackError> {
        Self::go_inspired(config)
    }

    /// Creates the production backend with explicit span/cache options.
    ///
    /// # Errors
    ///
    /// Returns an error if the target, stack size, or allocator layout is invalid.
    pub fn production_with_options(
        config: StackConfig,
        options: GoInspiredOptions,
    ) -> Result<Self, StackError> {
        Self::go_inspired_with_options(config, options)
    }

    /// Uses an existing Fixed Stack manager.
    pub fn fixed(manager: StackManager) -> Self {
        Self::Fixed(manager)
    }

    /// Creates a Go-inspired backend with its default span/cache options.
    ///
    /// # Errors
    ///
    /// Returns an error if the target, stack size, or allocator layout is invalid.
    pub fn go_inspired(config: StackConfig) -> Result<Self, StackError> {
        Ok(Self::GoInspired(GoInspiredStackManager::new(config)?))
    }

    /// Creates a Go-inspired backend with explicit span/cache options.
    ///
    /// # Errors
    ///
    /// Returns an error if the target, stack size, or allocator layout is invalid.
    pub fn go_inspired_with_options(
        config: StackConfig,
        options: GoInspiredOptions,
    ) -> Result<Self, StackError> {
        Ok(Self::GoInspired(GoInspiredStackManager::with_options(
            config, options,
        )?))
    }

    /// Flushes and removes this backend's cache on the current native thread.
    ///
    /// Worker-thread caches are also flushed automatically when their threads exit.
    /// Call this when a long-lived application thread is finished using this backend.
    ///
    /// # Errors
    ///
    /// Returns an error if the local cache cannot be accessed or flushed.
    pub fn flush_current_thread_cache(&self) -> Result<usize, StackError> {
        match self {
            Self::Fixed(_) => Ok(0),
            Self::GoInspired(manager) => flush_current_thread_cache(manager),
        }
    }

    pub(crate) fn allocate(&self) -> Result<StackLease, StackError> {
        match self {
            Self::Fixed(manager) => manager.allocate().map(StackLease::Fixed),
            Self::GoInspired(manager) => {
                let stack =
                    with_go_inspired_cache(manager, |cache| manager.allocate_cached(cache))?;
                Ok(StackLease::GoInspired {
                    stack,
                    manager: manager.clone(),
                })
            }
        }
    }
}

impl fmt::Debug for StackBackend {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fixed(_) => formatter.write_str("StackBackend::Fixed"),
            Self::GoInspired(_) => formatter.write_str("StackBackend::GoInspired"),
        }
    }
}

/// Type-erased RAII owner of one stack allocation.
///
/// The lease keeps the selected backend alive through its own ownership graph
/// and exposes only the common address-bounds contract to context setup.
pub(crate) enum StackLease {
    Fixed(Stack),
    GoInspired {
        stack: GoInspiredStack,
        manager: GoInspiredStackManager,
    },
}

impl StackLease {
    pub(crate) fn bounds(&self) -> StackBounds {
        match self {
            Self::Fixed(stack) => stack.bounds(),
            Self::GoInspired { stack, .. } => stack.bounds(),
        }
    }

    #[allow(dead_code)]
    pub(crate) fn usable_size(&self) -> usize {
        match self {
            Self::Fixed(stack) => stack.usable_size(),
            Self::GoInspired { stack, .. } => stack.usable_size(),
        }
    }

    #[allow(dead_code)]
    pub(crate) fn reserved_size(&self) -> usize {
        match self {
            Self::Fixed(stack) => stack.reserved_size(),
            Self::GoInspired { stack, .. } => stack.reserved_size(),
        }
    }
}

impl Drop for StackLease {
    fn drop(&mut self) {
        if let Self::GoInspired { stack, manager } = self {
            // On a different worker this naturally selects that worker's cache.
            // If the cache is unavailable or release fails, GoInspiredStack's
            // own Drop safely returns the still-live lease to the global pool.
            if let Err(error) =
                with_go_inspired_cache(manager, |cache| stack.release_to_cache(cache))
            {
                eprintln!(
                    "warning: Go-inspired local cache release failed; falling back to global pool: {error}"
                );
            }
        }
    }
}

impl fmt::Debug for StackLease {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fixed(stack) => formatter
                .debug_tuple("StackLease::Fixed")
                .field(&stack.bounds())
                .finish(),
            Self::GoInspired { stack, .. } => formatter
                .debug_tuple("StackLease::GoInspired")
                .field(&stack.bounds())
                .finish(),
        }
    }
}
