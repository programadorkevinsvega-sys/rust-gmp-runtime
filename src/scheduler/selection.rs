//! Queue selection, bounded stealing, and one-shot dispatch policy.

mod completion;
mod continuations;
#[path = "selection/sources.rs"]
mod sources;
mod wakeups;
