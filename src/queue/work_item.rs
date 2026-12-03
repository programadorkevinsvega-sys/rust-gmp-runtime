use std::fmt;
use std::panic::UnwindSafe;

use crate::routine::{Routine, RoutineId};

/// A routine and the one-shot payload that must travel with it through admission.
///
/// Queue membership does not claim the routine. The Scheduler must still obtain
/// an ExecutionPermit from Routine before handing this item to Machine.
pub struct WorkItem {
    routine: Routine,
    entry: Box<dyn FnOnce() + Send + UnwindSafe + 'static>,
}
impl WorkItem {
    /// Creates a work item with an owned, one-shot execution payload.
    pub fn new<F>(routine: Routine, entry: F) -> Self
    where
        F: FnOnce() + Send + UnwindSafe + 'static,
    {
        Self {
            routine,
            entry: Box::new(entry),
        }
    }
    /// Compatibility constructor for queue-only callers without an execution payload.
    ///
    /// New scheduling code should use `new` and supply the real entry closure.
    pub fn without_payload(routine: Routine) -> Self {
        Self::new(routine, || {})
    }
    /// Returns the routine identity carried by this item.
    pub fn routine(&self) -> &Routine {
        &self.routine
    }
    /// Returns the stable routine identifier.
    pub fn routine_id(&self) -> RoutineId {
        self.routine.id()
    }
    /// Splits the item into its routine and still-owned one-shot payload.
    pub fn into_parts(self) -> (Routine, Box<dyn FnOnce() + Send + UnwindSafe + 'static>) {
        (self.routine, self.entry)
    }
}
impl fmt::Debug for WorkItem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WorkItem")
            .field("routine_id", &self.routine.id())
            .finish_non_exhaustive()
    }
}
