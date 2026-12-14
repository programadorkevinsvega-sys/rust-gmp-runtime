//! Go-inspired production stack backend and its runtime lease contract.

use std::fmt;

use super::{
    GoInspiredOptions, GoInspiredStack, GoInspiredStackManager, StackBounds, StackConfig,
    StackError,
};

#[path = "backend/cache.rs"]
mod cache;
#[path = "backend/production.rs"]
mod production;
use cache::{flush_current_thread_cache, with_go_inspired_cache};

/// The only stack backend accepted by the routine runtime.
#[derive(Clone)]
pub enum StackBackend {
    /// Span-backed stacks with backend-owned thread-local Processor caches.
    GoInspired(GoInspiredStackManager),
}

impl StackBackend {
    /// Creates a Go-inspired backend with its default span/cache options.
    ///
    /// # Errors
    ///
    /// Returns an error if the platform or stack configuration is unsupported.
    pub fn go_inspired(config: StackConfig) -> Result<Self, StackError> {
        Ok(Self::GoInspired(GoInspiredStackManager::new(config)?))
    }

    /// Creates a Go-inspired backend with explicit span/cache options.
    ///
    /// # Errors
    ///
    /// Returns an error if the platform, stack configuration, or allocator layout is invalid.
    pub fn go_inspired_with_options(
        config: StackConfig,
        options: GoInspiredOptions,
    ) -> Result<Self, StackError> {
        Ok(Self::GoInspired(GoInspiredStackManager::with_options(
            config, options,
        )?))
    }

    /// Flushes this backend's cache on the current native thread.
    ///
    /// # Errors
    ///
    /// Returns an error if returning cached slots to the global pool fails.
    pub fn flush_current_thread_cache(&self) -> Result<usize, StackError> {
        match self {
            Self::GoInspired(manager) => flush_current_thread_cache(manager),
        }
    }

    pub(crate) fn allocate(&self) -> Result<StackLease, StackError> {
        match self {
            Self::GoInspired(manager) => {
                let stack =
                    with_go_inspired_cache(manager, |cache| manager.allocate_cached(cache))?;
                Ok(StackLease {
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
            Self::GoInspired(_) => formatter.write_str("StackBackend::GoInspired"),
        }
    }
}

/// RAII owner of one Go-inspired stack allocation.
pub(crate) struct StackLease {
    stack: GoInspiredStack,
    manager: GoInspiredStackManager,
}

impl StackLease {
    pub(crate) fn bounds(&self) -> StackBounds {
        self.stack.bounds()
    }

    #[expect(dead_code, reason = "retained for diagnostics")]
    pub(crate) fn usable_size(&self) -> usize {
        self.stack.usable_size()
    }

    #[expect(dead_code, reason = "retained for diagnostics")]
    pub(crate) fn reserved_size(&self) -> usize {
        self.stack.reserved_size()
    }
}

impl Drop for StackLease {
    fn drop(&mut self) {
        if let Err(error) =
            with_go_inspired_cache(&self.manager, |cache| self.stack.release_to_cache(cache))
        {
            eprintln!(
                "warning: Go-inspired local cache release failed; falling back to global pool: {error}"
            );
        }
    }
}

impl fmt::Debug for StackLease {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("StackLease::GoInspired")
            .field(&self.stack.bounds())
            .finish()
    }
}
