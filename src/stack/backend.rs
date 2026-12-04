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
            if !caches.contains_key(&key) {
                let cache = manager.processor_cache()?;
                caches.insert(key, cache);
            }
            let cache = caches.get_mut(&key).ok_or(StackError::MetricsInvariant {
                operation: "find the current thread's Go-inspired cache",
                observed: "cache insertion was not retained".to_owned(),
            })?;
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
            let _ = with_go_inspired_cache(manager, |cache| stack.release_to_cache(cache));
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

#[cfg(test)]
mod tests {
    use super::{StackBackend, StackConfig};
    use crate::stack::GoInspiredStackMetrics;

    fn metrics(backend: &StackBackend) -> GoInspiredStackMetrics {
        match backend {
            StackBackend::GoInspired(manager) => manager.metrics().unwrap_or_default(),
            StackBackend::Fixed(_) => unreachable!("test uses Go-inspired backend"),
        }
    }

    #[test]
    fn runtime_backend_uses_cached_allocate_and_release_on_one_worker() {
        let backend = StackBackend::go_inspired(StackConfig::new(32 * 1024).unwrap())
            .unwrap_or_else(|error| panic!("backend creation failed: {error}"));

        for _ in 0..128 {
            let lease = backend.allocate().unwrap_or_else(|error| panic!("allocate failed: {error}"));
            drop(lease);
        }

        let metrics = metrics(&backend);
        assert_eq!(metrics.allocations, 128);
        assert_eq!(metrics.releases, 128);
        assert_eq!(metrics.active_stacks, 0);
        assert_eq!(metrics.cache_misses, 1);
        assert_eq!(metrics.cache_hits, 127);
    }

    #[test]
    fn migrated_lease_returns_to_the_receiving_workers_cache() {
        let backend = StackBackend::go_inspired(StackConfig::new(32 * 1024).unwrap())
            .unwrap_or_else(|error| panic!("backend creation failed: {error}"));
        let lease = backend.allocate().unwrap_or_else(|error| panic!("allocate failed: {error}"));
        let worker_backend = backend.clone();

        std::thread::spawn(move || {
            drop(lease);
            let lease = worker_backend
                .allocate()
                .unwrap_or_else(|error| panic!("worker allocate failed: {error}"));
            drop(lease);
        })
        .join()
        .unwrap_or_else(|_| panic!("worker panicked"));

        let metrics = metrics(&backend);
        assert_eq!(metrics.allocations, 2);
        assert_eq!(metrics.releases, 2);
        assert_eq!(metrics.active_stacks, 0);
        assert_eq!(metrics.cache_misses, 1);
        assert_eq!(metrics.cache_hits, 1);
    }

    #[test]
    fn concurrent_workers_keep_independent_caches_and_allow_migration() {
        let backend = StackBackend::go_inspired(StackConfig::new(32 * 1024).unwrap())
            .unwrap_or_else(|error| panic!("backend creation failed: {error}"));
        let mut workers = Vec::new();
        for _ in 0..4 {
            let worker_backend = backend.clone();
            workers.push(std::thread::spawn(move || {
                for _ in 0..64 {
                    let lease = worker_backend
                        .allocate()
                        .unwrap_or_else(|error| panic!("worker allocate failed: {error}"));
                    drop(lease);
                }
            }));
        }
        for worker in workers {
            worker.join().unwrap_or_else(|_| panic!("worker panicked"));
        }

        let metrics = metrics(&backend);
        assert_eq!(metrics.allocations, 256);
        assert_eq!(metrics.releases, 256);
        assert_eq!(metrics.active_stacks, 0);
        assert!(metrics.cache_hits >= 4 * 63);
        assert_eq!(metrics.cache_misses, 4);
    }
}
