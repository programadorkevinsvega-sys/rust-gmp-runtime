use std::cell::RefCell;
use std::collections::HashMap;

use crate::stack::{GoInspiredStackManager, ProcessorStackCache, StackError};

thread_local! {
    /// Backend-owned local caches. They are created lazily on the thread that
    /// allocates or releases a lease and are flushed when that thread exits.
    ///
    /// A lease may migrate freely: it is returned to the cache of the thread
    /// that drops it, never to an assumed originating worker.
    static GO_INSPIRED_CACHES: RefCell<HashMap<usize, ProcessorStackCache>> =
        RefCell::new(HashMap::new());
}

/// Runs an allocator operation against this manager's cache on the current
/// native thread. Scheduler, Machine, Processor, and Routine never own the cache.
pub(super) fn with_go_inspired_cache<T>(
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

/// Flushes and removes an existing cache without creating one as a side effect.
pub(super) fn flush_current_thread_cache(
    manager: &GoInspiredStackManager,
) -> Result<usize, StackError> {
    let key = manager.cache_key();
    GO_INSPIRED_CACHES
        .try_with(|caches| {
            let mut caches = caches.try_borrow_mut().map_err(|_| StackError::MetricsInvariant {
                operation: "borrow the current thread's Go-inspired cache for flush",
                observed: "cache registry is already borrowed".to_owned(),
            })?;
            match caches.remove(&key) {
                Some(mut cache) => cache.flush_cache(),
                None => Ok(0),
            }
        })
        .map_err(|_| StackError::MetricsInvariant {
            operation: "access the current thread's Go-inspired cache for flush",
            observed: "thread-local cache registry is unavailable".to_owned(),
        })?
}
