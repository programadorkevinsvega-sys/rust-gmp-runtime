//! Operating-system boundary for native runtime mechanisms.
//!
//! Platform owns OS-specific memory, thread and system-interface operations.
//! It must remain independent of Stack, Processor, Machine and Runtime policy.
