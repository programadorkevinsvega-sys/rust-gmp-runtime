use crate::machine::{DispatchEvent, MachineId, ReusableSender};
use crate::routine::ExecutionPermit;
use crate::routine::{Routine, RoutineId};
use std::fmt;
use std::panic::UnwindSafe;
use std::sync::mpsc::{self, Receiver, Sender};

#[path = "work_item/drop.rs"]
mod drop_handler;

use super::completion::{
    WorkCompletionSender, WorkItemCompletionHandle, WorkItemError, WorkItemResult,
};
/// Thread-safe, one-shot entry payload carried by a WorkItem.
pub type WorkEntry = Box<dyn FnOnce() + Send + UnwindSafe + 'static>;

pub(crate) struct MachineDispatchParts {
    pub(crate) routine: Routine,
    pub(crate) entry: Option<WorkEntry>,
    pub(crate) permit: Option<ExecutionPermit>,
    pub(crate) completion: Option<ReusableSender<DispatchEvent>>,
    pub(crate) machine_id: Option<MachineId>,
}

/// A routine, its one-shot execution payload, and its completion channel.
///
/// Queue membership does not claim the routine. The Scheduler must still obtain
/// an ExecutionPermit from Routine before handing this item to Machine.
pub struct WorkItem {
    routine: Routine,
    entry: Option<WorkEntry>,
    completion_sender: Option<Sender<WorkItemResult>>,
    completion_receiver: Option<Receiver<WorkItemResult>>,
    execution_permit: Option<ExecutionPermit>,
    dispatch_completion: Option<ReusableSender<DispatchEvent>>,
    dispatch_machine: Option<MachineId>,
    /// Worker that last executed this continuation; independent of its next target.
    dispatch_origin_machine: Option<MachineId>,
    legacy_routine_only: bool,
}
impl WorkItem {
    /// Creates a work item with an owned, one-shot execution payload and result channel.
    pub fn new<F>(routine: Routine, entry: F) -> Self
    where
        F: FnOnce() + Send + UnwindSafe + 'static,
    {
        let (completion_sender, completion_receiver) = mpsc::channel();
        Self {
            routine,
            entry: Some(Box::new(entry)),
            completion_sender: Some(completion_sender),
            completion_receiver: Some(completion_receiver),
            execution_permit: None,
            dispatch_completion: None,
            dispatch_machine: None,
            dispatch_origin_machine: None,
            legacy_routine_only: false,
        }
    }

    /// Compatibility constructor for queue-only callers without an execution payload.
    ///
    /// New scheduling code should use new and supply the real one-shot closure.
    pub fn without_payload(routine: Routine) -> Self {
        let mut item = Self::new(routine, || {});
        item.legacy_routine_only = true;
        item
    }

    /// Converts a compatibility-only item to its routine without losing a real payload.
    ///
    /// Conversion is allowed only when the item was created without a payload and
    /// its completion handle was never taken. Otherwise the original item is returned.
    ///
    /// # Errors
    /// Returns the original WorkItem when it contains a real payload or an extracted completion handle.
    pub fn into_legacy_routine(mut self) -> Result<Routine, Self> {
        if !self.legacy_routine_only || self.completion_receiver.is_none() {
            return Err(self);
        }
        drop(self.completion_sender.take());
        drop(self.completion_receiver.take());
        Ok(self.routine.clone())
    }

    /// Returns the routine carried by this item.
    pub fn routine(&self) -> &Routine {
        &self.routine
    }

    /// Returns the stable routine identifier.
    pub fn routine_id(&self) -> RoutineId {
        self.routine.id()
    }

    /// Takes the associated completion receiver exactly once, before queue admission.
    pub fn take_completion_handle(&mut self) -> Option<WorkItemCompletionHandle> {
        self.completion_receiver
            .take()
            .map(|receiver| WorkItemCompletionHandle {
                routine_id: self.routine.id(),
                receiver,
            })
    }

    /// Splits the item into its routine, entry payload, and completion sender.
    ///
    /// # Errors
    ///
    /// Returns MissingExecutionPayload when called for a suspended continuation.
    pub fn into_parts(self) -> Result<(Routine, WorkEntry, WorkCompletionSender), WorkItemError> {
        let (routine, entry, completion) = match self.into_dispatch_parts() {
            Ok(parts) => parts,
            Err(item) => {
                drop(item);
                return Err(WorkItemError::MissingCompletionSender);
            }
        };
        match entry {
            Some(entry) => Ok((routine, entry, completion)),
            None => Err(WorkItemError::MissingExecutionPayload),
        }
    }

    /// Creates a queue item for a suspended continuation and preserves its last
    /// execution worker for accurate migration accounting on the next resume.
    /// The stack and instruction pointer remain owned by Routine.
    pub(crate) fn from_continuation(
        routine: Routine,
        completion: WorkCompletionSender,
        last_machine_id: MachineId,
    ) -> Self {
        Self {
            routine,
            entry: None,
            completion_sender: Some(completion.0),
            completion_receiver: None,
            execution_permit: None,
            dispatch_completion: None,
            dispatch_machine: None,
            dispatch_origin_machine: Some(last_machine_id),
            legacy_routine_only: false,
        }
    }

    /// Returns the worker that last executed this item, if it is a continuation.
    pub(crate) fn dispatch_origin_machine(&self) -> Option<MachineId> {
        self.dispatch_origin_machine
    }

    /// Creates a machine-queue item with an exclusive permit and dispatch channel.
    pub(crate) fn for_machine_dispatch(
        machine_id: MachineId,
        routine: Routine,
        entry: Option<WorkEntry>,
        permit: ExecutionPermit,
        completion: ReusableSender<DispatchEvent>,
    ) -> Self {
        Self::for_machine_dispatch_from(
            machine_id,
            machine_id,
            routine,
            entry,
            permit,
            completion,
        )
    }

    /// Creates a dispatch item while preserving the worker that last ran a continuation.
    pub(crate) fn for_machine_dispatch_from(
        machine_id: MachineId,
        origin_machine_id: MachineId,
        routine: Routine,
        entry: Option<WorkEntry>,
        permit: ExecutionPermit,
        completion: ReusableSender<DispatchEvent>,
    ) -> Self {
        Self {
            routine,
            entry,
            completion_sender: None,
            completion_receiver: None,
            execution_permit: Some(permit),
            dispatch_completion: Some(completion),
            dispatch_machine: Some(machine_id),
            dispatch_origin_machine: Some(origin_machine_id),
            legacy_routine_only: false,
        }
    }

    /// Splits a machine-queue item into execution state without losing its payload.
    pub(crate) fn into_machine_dispatch_parts(mut self) -> MachineDispatchParts {
        MachineDispatchParts {
            routine: self.routine.clone(),
            entry: self.entry.take(),
            permit: self.execution_permit.take(),
            completion: self.dispatch_completion.take(),
            machine_id: self
                .dispatch_origin_machine
                .take()
                .or_else(|| self.dispatch_machine.take()),
        }
    }

    /// Splits either an initial item or a yielded continuation without
    /// fabricating or re-executing an entry closure.
    pub(crate) fn into_dispatch_parts(
        mut self,
    ) -> Result<(Routine, Option<WorkEntry>, WorkCompletionSender), Self> {
        if self.completion_sender.is_none() || self.dispatch_completion.is_some() {
            return Err(self);
        }
        let routine = self.routine.clone();
        let entry = self.entry.take();
        let completion = match self.completion_sender.take() {
            Some(sender) => WorkCompletionSender(sender),
            None => return Err(self),
        };
        drop(self.completion_receiver.take());
        Ok((routine, entry, completion))
    }
}

impl fmt::Debug for WorkItem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WorkItem")
            .field("routine_id", &self.routine.id())
            .field(
                "completion_handle_available",
                &self.completion_receiver.is_some(),
            )
            .finish_non_exhaustive()
    }
}
