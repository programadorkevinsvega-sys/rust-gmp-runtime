use crate::stack::{StackConfig, StackError, VmaSnapshot};
use std::sync::Arc;

use super::cache::{ProcessorStackCache, record_failure};
use super::layout::GoInspiredOptions;
use super::lease::GoInspiredStack;
use super::manager::Inner;
use super::metrics::{AtomicMetrics, GoInspiredStackMetrics};
use super::span::local_free_state;
use super::timing::GoInspiredTimingSnapshot;

/// Span-backed allocator using native spans, global pools, and local caches.
#[derive(Clone)]
pub struct GoInspiredStackManager {
    inner: Arc<Inner>,
}

impl GoInspiredStackManager {
    /// Creates a manager with the 32 KiB cache target and 64-slot spans.
    ///
    /// # Errors
    ///
    /// Returns an error for unsupported targets, invalid dimensions, overflow,
    /// or an invalid system page size.
    pub fn new(config: StackConfig) -> Result<Self, StackError> {
        Self::with_options(config, GoInspiredOptions::default())
    }

    /// Creates a manager with explicit experimental cache and span sizing.
    ///
    /// # Errors
    ///
    /// Returns an error for unsupported targets, invalid dimensions, overflow,
    /// or an invalid system page size.
    pub fn with_options(
        config: StackConfig,
        options: GoInspiredOptions,
    ) -> Result<Self, StackError> {
        Ok(Self {
            inner: Inner::new(config, options, false)?,
        })
    }

    /// Creates a manager intended for benchmark timing collection.
    ///
    /// # Errors
    ///
    /// Returns the same validation errors as [`Self::with_options`].
    pub fn new_benchmarked(
        config: StackConfig,
        options: GoInspiredOptions,
    ) -> Result<Self, StackError> {
        Ok(Self {
            inner: Inner::new(config, options, true)?,
        })
    }

    /// Returns the page-aligned usable capacity of each routine stack, in bytes.
    ///
    /// The requested size is rounded up to the operating system page size. The
    /// guard page and span-slot padding are not included in this value.
    pub fn stack_size(&self) -> usize {
        self.inner.layout.usable_size
    }

    /// Stable identity used by the runtime adapter to select this manager's
    /// current-thread cache without exposing cache ownership to other subsystems.
    pub(crate) fn cache_key(&self) -> usize {
        Arc::as_ptr(&self.inner) as usize
    }

    /// Creates an empty cache for exclusive use by one worker thread or backend adapter.
    ///
    /// # Errors
    ///
    /// Returns an error if reserving the cache metadata fails.
    pub fn processor_cache(&self) -> Result<ProcessorStackCache, StackError> {
        ProcessorStackCache::new(Arc::clone(&self.inner))
            .map_err(|error| record_failure(&self.inner.metrics, error, true))
    }

    /// Allocates a lease from the global class pool.
    ///
    /// # Errors
    ///
    /// Returns an error if admission, mapping, slot activation, accounting, or
    /// synchronization fails.
    pub fn allocate(&self) -> Result<GoInspiredStack, StackError> {
        self.inner
            .allocate_global()
            .map_err(|error| record_failure(&self.inner.metrics, error, true))
    }
}

mod cached;
mod metrics;
mod spans;
