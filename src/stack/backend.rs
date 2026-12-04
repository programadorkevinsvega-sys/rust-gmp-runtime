//! Selectable stack allocation backends with one runtime lease contract.

use std::fmt;

use super::{
    GoInspiredOptions, GoInspiredStack, GoInspiredStackManager, Stack, StackBounds, StackConfig,
    StackError, StackManager,
};

/// Selects the allocator used when a routine acquires its stack.
///
/// Both backends provide the same stable-address and guard-page contract.
/// The Fixed backend remains the default; Go-inspired can be selected for
/// controlled testing and comparative measurements.
#[derive(Clone)]
pub enum StackBackend {
    /// Individually mapped stacks with one guard page per stack.
    Fixed(StackManager),
    /// Span-backed stacks with a global pool and optional Processor caches.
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
            Self::GoInspired(manager) => manager.allocate().map(StackLease::GoInspired),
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
    GoInspired(GoInspiredStack),
}

impl StackLease {
    pub(crate) fn bounds(&self) -> StackBounds {
        match self {
            Self::Fixed(stack) => stack.bounds(),
            Self::GoInspired(stack) => stack.bounds(),
        }
    }

    #[allow(dead_code)]
    pub(crate) fn usable_size(&self) -> usize {
        match self {
            Self::Fixed(stack) => stack.usable_size(),
            Self::GoInspired(stack) => stack.usable_size(),
        }
    }

    #[allow(dead_code)]
    pub(crate) fn reserved_size(&self) -> usize {
        match self {
            Self::Fixed(stack) => stack.reserved_size(),
            Self::GoInspired(stack) => stack.reserved_size(),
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
            Self::GoInspired(stack) => formatter
                .debug_tuple("StackLease::GoInspired")
                .field(&stack.bounds())
                .finish(),
        }
    }
}
