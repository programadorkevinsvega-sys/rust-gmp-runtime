//! Queue selection, bounded stealing, and one-shot dispatch policy.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::machine::{MachineId, RoutineJoinHandle};
use crate::metrics::QueueSource;
use crate::queue::{WorkCompletionSender, WorkItem, WorkItemError};

mod completion;
mod continuations;

use super::{Scheduler, SchedulerError};

impl Scheduler {
    pub(super) fn take_next_work(&self) -> Result<Option<(WorkItem, MachineId)>, SchedulerError> {
        self.process_wakeups()?;
        let local_index =
            self.next_processor.fetch_add(1, Ordering::Relaxed) % self.machine_ids.len();
        let source_start = self.next_source.fetch_add(1, Ordering::Relaxed) % 5;

        // Rotate the first-choice source so sustained external injection cannot
        // indefinitely starve global or Processor-local work.
        for offset in 0..5 {
            match (source_start + offset) % 5 {
                0 => {
                    if let Some(processor) = self.processors.iter().nth(local_index) {
                        if let Some(item) = processor
                            .take_scheduled_work_item()
                            .map_err(SchedulerError::Processor)?
                        {
                            let machine_id = self.machine_ids[local_index];
                            self.stats.selected(QueueSource::Local);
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
                        self.stats.selected(QueueSource::Injection);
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
                        self.stats.selected(QueueSource::Global);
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
                        self.stats.steal_attempted();
                        match victim.steal_work_item() {
                            Ok(Some(item)) => {
                                self.stats.steal_successful();
                                let machine_id = self.machine_ids[local_index];
                                self.stats.selected(QueueSource::Stealing);
                                return Ok(Some((item, machine_id)));
                            }
                            Ok(None) => self.stats.steal_failed(),
                            Err(error) => {
                                self.stats.steal_failed();
                                return Err(SchedulerError::Processor(error));
                            }
                        }
                    }
                }
                4 => {
                    if let Some(item) = self.take_continuation()? {
                        self.stats.selected(QueueSource::Continuation);
                        return Ok(Some((item, self.select_machine())));
                    }
                }
                _ => unreachable!("source index is reduced modulo five"),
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
        self.stats.attempted(machine_id.index());
        let (routine, entry, completion) = item.into_dispatch_parts();
        let routine_id = routine.id();
        let is_continuation = entry.is_none();
        let permit = match routine.try_start() {
            Ok(permit) => permit,
            Err(error) => {
                if is_continuation {
                    self.release_continuation_claim(routine_id);
                }
                self.stats.failed();
                drop(completion.send(Err(WorkItemError::WorkerFailed(format!(
                    "routine {} could not be claimed: {error}",
                    routine_id.get()
                )))));
                return None;
            }
        };
        if !is_continuation {
            if let Err(error) = routine.install_wake_notifier(Arc::clone(&self.wake_notifier)) {
                self.stats.failed();
                drop(completion.send(Err(WorkItemError::WorkerFailed(format!(
                    "routine {} could not register scheduler wakeup: {error}",
                    routine_id.get()
                )))));
                return None;
            }
        }
        let continuation_channel = if is_continuation {
            self.take_continuation_channel(routine_id)
        } else {
            None
        };
        if is_continuation && continuation_channel.is_none() {
            self.release_continuation_claim(routine_id);
            self.stats.failed();
            drop(completion.send(Err(WorkItemError::WorkerFailed(
                "yielded continuation lost its persistent dispatch channel".into(),
            ))));
            return None;
        }
        let dispatched = match self.runtime.lock() {
            Ok(runtime) => match entry {
                Some(entry) => runtime.dispatch_claimed_to(machine_id, routine, permit, entry),
                None => {
                    let Some((sender, join)) = continuation_channel else {
                        self.stats.failed();
                        drop(completion.send(Err(WorkItemError::WorkerFailed(
                            "yielded continuation lost its persistent dispatch channel".into(),
                        ))));
                        return None;
                    };
                    match runtime.dispatch_continuation_to(machine_id, routine, permit, sender) {
                        Ok(()) => Ok(join),
                        Err(error) => Err(error),
                    }
                }
            },
            Err(error) => {
                if is_continuation {
                    self.release_continuation_claim(routine_id);
                }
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
                if is_continuation {
                    self.release_continuation_claim(routine_id);
                }
                self.stats.failed();
                drop(completion.send(Err(WorkItemError::WorkerFailed(error.to_string()))));
                None
            }
        }
    }
}
