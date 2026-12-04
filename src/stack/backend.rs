//! Selectable stack allocation backends with one runtime lease contract.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;

use super::{
    GoInspiredOptions, GoInspiredStack, GoInspiredStackManager, ProcessorStackCache, Stack,
    StackBounds, StackConfig, StackError, StackManager,
};

thread_local! {
    /// Backend-owned local caches. They are created lazily on the thread that
    /// allocates or releases a lease and are flushed when that thread exits.
    ///
    /// A lease may migrate freely: it is returned to the cache of the thread
    /// that drops it, never to an assumed originating worker.
    static GO_INSPIRED_CACHES: RefCell<HashMap<usize, ProcessorStackCache>> =
        RefCell::new(HashMap::new());
}

/// Selects the allocator used when a routine acquires its stack.
///
/// Both backends provide the same stable-address and guard-page contract.
/// The Fixed backend remains the default; Go-inspired can be selected for
/// controlled testing and comparative measurements.
#[derive(Clone)]
pub enum StackBackend {
    /// Individually mapped stacks with one guard page per stack.
    Fixed(StackManager),
    /// Span-backed stacks with backend-owned thread-local Processor caches.
    GoInspired(GoInspiredStackManager),
}

impl StackBackend {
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

    pub(crate) fn allocate(&self) -> Result<StackLease, StackError> {
        match self {
            Self::Fixed(manager) => manager.allocate().map(StackLease::Fixed),
            Self::GoInspired(manager) => {
                let stack = with_go_inspired_cache(manager, |cache| {
                    manager.allocate_cached(cache)
                })?;
                Ok(StackLease::GoInspired {
                    stack,
                    manager: manager.clone(),
                })
            }
        }
    }
}

/// Runs an allocator operation against this manager's cache on the current
/// native thread. The cache itself remains an implementation detail of the
/// Go-inspired backend; Scheduler, Machine, Processor, and Routine do not own it.
fn with_go_inspired_cache<T>(
    manager: &GoInspiredStackManager,
    operation: impl FnOnce(&mut ProcessorStackCache) -> Result<T, StackError>,
) -> Result<T, StackError> {
    let key = manager.cache_key();
    GO_INSPIRED_CACHES
        .try_with(|caches| {
            let mut caches = caches.try_borrow_mut().map_err(|_| StackError::MetricsInvariant {
                operation: "borrow the current thread's Go-inspired cache",
                observed: "cache registry is already borrowed".to_owned(),
            })?;
            let cache = match caches.entry(key) {
                std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    entry.insert(manager.processor_cache()?)
                }
            };
            operation(cache)
        })
        .map_err(|_| StackError::MetricsInvariant {
            operation: "access the current thread's Go-inspired cache",
            observed: "thread-local cache registry is unavailable".to_owned(),
        })?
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
                drop(error);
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

