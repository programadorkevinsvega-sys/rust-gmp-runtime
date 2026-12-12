use super::*;

impl GoInspiredStackManager {
    /// Returns the page-aligned usable stack capacity, excluding guard pages and padding.
    pub fn stack_size(&self) -> usize {
        self.inner.layout.usable_size
    }

    /// Returns the configured warm-span retention target for `trim()`.
    pub fn retained_spans(&self) -> usize {
        self.inner.layout.retained_spans
    }

    /// Releases completely idle spans beyond the configured retention count.
    ///
    /// A span referenced by a lease or local cache is never released.
    ///
    /// # Errors
    ///
    /// Returns an error if admission, metadata allocation, or accounting fails.
    pub fn trim(&self) -> Result<usize, StackError> {
        self.inner
            .trim()
            .map_err(|error| record_failure(&self.inner.metrics, error, false))
    }

    /// Trims empty spans to a caller-selected retention target.
    ///
    /// Callers may lower the target in response to memory pressure or raise it
    /// to retain warm capacity. The pressure signal and cache quiescence remain
    /// responsibilities of the caller; spans referenced by leases or caches
    /// are never released.
    ///
    /// # Errors
    ///
    /// Returns an error if admission, metadata allocation, or accounting fails.
    pub fn trim_to_retained_spans(&self, retained_spans: usize) -> Result<usize, StackError> {
        self.inner
            .trim_to_retained_spans(retained_spans)
            .map_err(|error| record_failure(&self.inner.metrics, error, false))
    }

    /// Flushes the supplied set of local caches at a caller-coordinated safe
    /// point. The caller must pass every cache belonging to this manager.
    ///
    /// # Errors
    ///
    /// Returns an error if a cache belongs to another manager or any pool
    /// transfer fails. Caches successfully flushed before an error remain
    /// flushed.
    pub fn flush_all_caches(
        &self,
        caches: &mut [&mut ProcessorStackCache],
    ) -> Result<usize, StackError> {
        if caches.iter().any(|cache| !cache.belongs_to(&self.inner)) {
            return Err(record_failure(
                &self.inner.metrics,
                StackError::MetricsInvariant {
                    operation: "flush a cache belonging to another Go-inspired manager",
                    observed: "foreign cache".to_owned(),
                },
                false,
            ));
        }
        let mut flushed_slots = 0_usize;
        for cache in caches.iter_mut() {
            flushed_slots = flushed_slots
                .checked_add(cache.flush_cache()?)
                .ok_or(StackError::SizeOverflow)?;
        }
        Ok(flushed_slots)
    }

    /// Flushes every supplied local cache and releases every fully idle span.
    ///
    /// This operation is intended for a coordinated scheduler safe point. All
    /// live caches must be supplied, and active leases remain untouched.
    ///
    /// # Errors
    ///
    /// Returns an error if a cache is foreign, a cache transfer fails, or a
    /// span cannot be safely unmapped.
    pub fn flush_all_caches_and_release_empty_spans(
        &self,
        caches: &mut [&mut ProcessorStackCache],
    ) -> Result<usize, StackError> {
        self.flush_all_caches(caches)?;
        self.release_empty_spans()
    }

    /// Purges every fully idle span after flushing all supplied worker caches.
    ///
    /// The caller must coordinate a scheduler safe point and provide every live cache.
    /// Active leases are never reclaimed.
    ///
    /// # Errors
    ///
    /// Returns an error for foreign caches, cache transfer failures, or unsafe span release.
    pub fn purge(&self, caches: &mut [&mut ProcessorStackCache]) -> Result<usize, StackError> {
        self.flush_all_caches_and_release_empty_spans(caches)
    }

    /// Returns the address ranges owned by the Go-inspired stack spans.
    ///
    /// These ranges let Linux VMA snapshots distinguish stack reservations from
    /// unrelated anonymous mappings without guessing from pathname labels.
    ///
    /// # Errors
    ///
    /// Returns an error if the pool lock is poisoned or a range overflows.
    pub fn reserved_span_ranges(&self) -> Result<Vec<(usize, usize)>, StackError> {
        let state = self.inner.pool.lock_class(0, &self.inner.metrics)?;
        let mut ranges = Vec::new();
        ranges
            .try_reserve_exact(state.spans.len())
            .map_err(|error| StackError::SystemCall {
                operation: "reserve stack span range snapshot",
                source: std::io::Error::other(error),
            })?;
        for span in &state.spans {
            let (start, length) = span.mapping_bounds();
            let end = start.checked_add(length).ok_or(StackError::SizeOverflow)?;
            ranges.push((start, end));
        }
        Ok(ranges)
    }

    /// Releases every span with no active or locally cached slots.
    ///
    /// Unlike [`Self::trim`], this ignores the configured warm-span retention
    /// target. Local caches must be flushed separately before this call.
    ///
    /// # Errors
    ///
    /// Returns an error if a span cannot be safely unmapped or accounting fails.
    pub fn release_empty_spans(&self) -> Result<usize, StackError> {
        self.inner
            .release_empty_spans()
            .map_err(|error| record_failure(&self.inner.metrics, error, false))
    }

    /// Returns the number of real size classes owned by this manager.
    pub fn class_count(&self) -> usize {
        self.inner.pool.class_count()
    }

    /// Returns the configured number of slots requested by each cache refill.
    pub fn cache_refill_target(&self) -> usize {
        self.inner.layout.cache_target
    }

    /// Returns the maximum whole-slot refill size supported by this cache.
    pub fn cache_refill_capacity(&self) -> usize {
        self.inner.layout.cache_capacity
    }

    /// Returns the page size used by the span layout.
    pub fn page_size(&self) -> usize {
        self.inner.layout.page_size
    }

    #[cfg(test)]
    pub(in crate::stack::go_inspired) fn fail_next_span_protection_for_test(
        &self,
    ) -> Result<(), StackError> {
        let state = self.inner.pool.lock_class(0, &self.inner.metrics)?;
        let span = state.spans.first().ok_or(StackError::MetricsInvariant {
            operation: "inject span protection failure",
            observed: "no spans".to_owned(),
        })?;
        span.mapping.fail_next_protection_for_test();
        Ok(())
    }

    #[cfg(test)]
    pub(in crate::stack::go_inspired) fn fail_next_span_release_for_test(
        &self,
    ) -> Result<(), StackError> {
        let state = self.inner.pool.lock_class(0, &self.inner.metrics)?;
        let span = state.spans.first().ok_or(StackError::MetricsInvariant {
            operation: "inject span release failure",
            observed: "no spans".to_owned(),
        })?;
        span.mapping.fail_next_release_for_test();
        Ok(())
    }
}
