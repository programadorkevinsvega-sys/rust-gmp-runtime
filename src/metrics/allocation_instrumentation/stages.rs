/// Dispatch stage used to attribute successful allocations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(usize)]
pub enum AllocationStage {
    /// Scheduler pump selection, admission handoff, and in-flight bookkeeping.
    SchedulerSelection = 0,
    /// Publication of a yielded continuation back into scheduler-owned queues.
    ContinuationPublication = 1,
    /// Worker dispatch setup before entering the routine context.
    WorkerDispatch = 2,
    /// First execution of a routine's one-shot entry closure.
    RoutineStart = 3,
    /// Execution after returning to a previously suspended stackful context.
    RoutineResume = 4,
    /// Publication of the yielded, waiting, or terminal worker outcome.
    OutcomePublication = 5,
}

impl AllocationStage {
    pub(super) const fn index(self) -> usize {
        self as usize
    }

    /// Returns the stable machine-readable stage name.
    pub const fn label(self) -> &'static str {
        match self {
            Self::SchedulerSelection => "scheduler_selection",
            Self::ContinuationPublication => "continuation_publication",
            Self::WorkerDispatch => "worker_dispatch",
            Self::RoutineStart => "routine_start",
            Self::RoutineResume => "routine_resume",
            Self::OutcomePublication => "outcome_publication",
        }
    }
}
