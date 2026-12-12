//! Private architecture-specific context switching.

#![allow(unsafe_code)]

mod error;
pub(crate) use error::ContextError;
pub(crate) mod machine;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(crate) mod resumable;
pub(crate) mod switch;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(crate) mod arch;

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
#[path = "tests.rs"]
mod tests;

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
pub(crate) mod abi_test_support;

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
mod abi_resumable_test_support;

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
mod abi_tests;

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
#[path = "resumable_tests.rs"]
mod resumable_tests;
