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
    /// Construction of the yielded continuation event.
    YieldEventConstruction = 6,
    /// Sending the yielded continuation event to the scheduler.
    YieldEventSend = 7,
    /// Sending a terminal completion event to the scheduler.
    CompletionEventSend = 8,
    /// Releasing the sender retained by a yielded event.
    YieldSenderRelease = 9,
    /// Releasing the sender retained by a waiting event.
    WaitingSenderRelease = 10,
    /// Dropping the execution permit after publishing an outcome.
    PermitRelease = 11,
    /// Dropping a dispatch task after its outcome has been published.
    DispatchTaskDrop = 12,
    /// Releasing a terminal completion sender.
    CompletionSenderRelease = 13,
    /// Sending a waiting event to the scheduler.
    WaitingEventSend = 14,
    /// Handling a failed yield-event publication.
    YieldSendErrorRecovery = 15,
    /// Handling an exceptional dispatch failure before completion publication.
    OutcomeFailureHandling = 16,
    /// Releasing the routine reference owned by a dispatch task.
    RoutineFieldRelease = 17,
    /// Releasing the initial entry closure owned by a dispatch task.
    EntryFieldRelease = 18,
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
            Self::YieldEventConstruction => "yield_event_construction",
            Self::YieldEventSend => "yield_event_send",
            Self::CompletionEventSend => "completion_event_send",
            Self::YieldSenderRelease => "yield_sender_release",
            Self::WaitingSenderRelease => "waiting_sender_release",
            Self::PermitRelease => "permit_release",
            Self::DispatchTaskDrop => "dispatch_task_drop",
            Self::CompletionSenderRelease => "completion_sender_release",
            Self::WaitingEventSend => "waiting_event_send",
            Self::YieldSendErrorRecovery => "yield_send_error_recovery",
            Self::OutcomeFailureHandling => "outcome_failure_handling",
            Self::RoutineFieldRelease => "routine_field_release",
            Self::EntryFieldRelease => "entry_field_release",
        }
    }
}
