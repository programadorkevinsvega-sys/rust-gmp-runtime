use crate::stack::{GoInspiredOptions, StackConfig, StackError};

use super::StackBackend;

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

}
