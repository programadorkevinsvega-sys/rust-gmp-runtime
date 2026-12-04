//! Queue selection, bounded stealing, and one-shot dispatch policy.

use std::sync::atomic::Ordering;

use crate::machine::{MachineId, RoutineJoinError, RoutineJoinHandle};
use crate::metrics::QueueSource;
use crate::queue::{WorkCompletionSender, WorkItem, WorkItemError};

use super::{Scheduler, SchedulerError};

impl Scheduler {
    pub(super) fn take_next_work(&self) -> Result<Option<(WorkItem, MachineId)>, SchedulerError> {
        let local_index =
            self.next_processor.fetch_add(1, Ordering::Relaxed) % self.machine_ids.len();
        let source_start = self.next_source.fetch_add(1, Ordering::Relaxed) % 4;

        // Rotate the first-choice source so sustained external injection cannot
        // indefinitely starve global or Processor-local work.
        for offset in 0..4 {
            match (source_start + offset) % 4 {
                0 => {
                    if let Some(processor) = self.processors.iter().nth(local_index) {
                        if let Some(item) = processor
                            .take_scheduled_work_item()
                            .map_err(SchedulerError::Processor)?
                        {
                            let machine_id = self.machine_ids[local_index];
                            self.stats.selected(QueueSource::Local, machine_id.index());
                            return Ok(Some((item, machine_id)));
                        }
                    }
                }
                1 => {
                    if let Some(item) = self
                        .admission
                        .take_injection()
                        .map_err(SchedulerError::Queue)?
                    {
                        let machine_id = self.select_machine();
                        self.stats.selected(QueueSource::Injection, machine_id.index());
                        return Ok(Some((item, machine_id)));
                    }
                }
                2 => {
                    if let Some(item) = self
                        .admission
                        .take_global()
                        .map_err(SchedulerError::Queue)?
                    {
                        let machine_id = self.select_machine();
                        self.stats.selected(QueueSource::Global, machine_id.index());
                        return Ok(Some((item, machine_id)));
                    }
                }
                3 => {
                    // Bounded stealing: inspect each other Processor at most once
                    // and move one item; no queue lock survives this operation.
                    for victim_offset in 1..self.processors.len() {
                        let victim_index = (local_index + victim_offset) % self.processors.len();
                        let victim = self.processors.iter().nth(victim_index).ok_or_else(|| {
                            SchedulerError::Synchronization(
                                "Processor pool index changed unexpectedly".into(),
                            )
                        })?;
                        if let Some(item) = victim
                            .steal_work_item()
                            .map_err(SchedulerError::Processor)?
                        {
                            let machine_id = self.machine_ids[local_index];
                            self.stats.selected(QueueSource::Stealing, machine_id.index());
                            return Ok(Some((item, machine_id)));
                        }
                    }
                }
                _ => unreachable!("source index is reduced modulo four"),
            }
        }
        Ok(None)
    }

    pub(super) fn dispatch_item(&self, item: WorkItem, machine_id: MachineId) {
        if let Some((completion, join)) = self.prepare_dispatch(item, machine_id) {
            self.complete_dispatch(completion, join);
        }
    }

    pub(super) fn prepare_dispatch(
        &self,
        item: WorkItem,
        machine_id: MachineId,
    ) -> Option<(WorkCompletionSender, RoutineJoinHandle)> {
        self.stats.attempted();
        let (routine, entry, completion) = item.into_parts();
        let routine_id = routine.id();
        let permit = match routine.try_start() {
            Ok(permit) => permit,
            Err(error) => {
                self.stats.failed();
                drop(completion.send(Err(WorkItemError::WorkerFailed(format!(
                    "routine {} could not be claimed: {error}",
                    routine_id.get()
                )))));
                return None;
            }
        };
        let dispatched = match self.runtime.lock() {
            Ok(runtime) => runtime.dispatch_claimed_to(machine_id, routine, permit, entry),
            Err(error) => {
                self.stats.failed();
                drop(completion.send(Err(WorkItemError::WorkerFailed(format!(
                    "runtime manager lock poisoned: {error}"
                )))));
                return None;
            }
        };
        match dispatched {
            Ok(join) => Some((completion, join)),
            Err(error) => {
                self.stats.failed();
                drop(completion.send(Err(WorkItemError::WorkerFailed(error.to_string()))));
                None
            }
        }
    }

    pub(super) fn complete_dispatch(
        &self,
        completion: WorkCompletionSender,
        join: RoutineJoinHandle,
    ) {
        let outcome = match join.join() {
            Ok(()) => Ok(()),
            Err(RoutineJoinError::Execution(error)) => Err(WorkItemError::Execution(error)),
            Err(error @ RoutineJoinError::WorkerFailed { .. })
            | Err(error @ RoutineJoinError::CompletionLost { .. }) => {
                Err(WorkItemError::WorkerFailed(error.to_string()))
            }
        };
        if outcome.is_ok() {
            self.stats.completed();
        } else {
            self.stats.failed();
        }
        drop(completion.send(outcome));
    }

    fn select_machine(&self) -> MachineId {
        let index = self.next_machine.fetch_add(1, Ordering::Relaxed) % self.machine_ids.len();
        self.machine_ids[index]
    }
}
