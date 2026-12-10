use std::sync::Arc;

use crate::machine::RoutineJoinHandle;
use crate::queue::{WorkCompletionSender, WorkItem, WorkItemError};

use super::super::Scheduler;

impl Scheduler {
    pub(in crate::scheduler) fn dispatch_item(&self, item: WorkItem) {
        if let Some((completion, join)) = self.prepare_dispatch(item) {
            self.complete_dispatch(completion, join);
        }
    }

    pub(in crate::scheduler) fn prepare_dispatch(
        &self,
        item: WorkItem,
    ) -> Option<(WorkCompletionSender, RoutineJoinHandle)> {
        let (routine, entry, completion) = match item.into_dispatch_parts() {
            Ok(parts) => parts,
            Err(item) => {
                let routine_id = item.routine_id();
                let detail = match item.routine().state() {
                    Ok(
                        crate::routine::RoutineState::Created
                        | crate::routine::RoutineState::Runnable,
                    ) => match item.routine().discard() {
                        Ok(()) => "routine discarded".to_owned(),
                        Err(error) => format!("routine rollback failed: {error}"),
                    },
                    Ok(state) => format!("unexpected routine state {state:?}"),
                    Err(error) => format!("routine state unavailable: {error}"),
                };
                drop(item);
                self.stats.failed();
                eprintln!(
                    "scheduler cannot dispatch WorkItem for routine {} without a completion sender: {detail}",
                    routine_id.get()
                );
                return None;
            }
        };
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
        let dispatched = match self.runtime.read() {
            Ok(runtime) => match entry {
                Some(entry) => runtime.dispatch_claimed_any(routine, permit, entry),
                None => {
                    let Some((sender, join)) = continuation_channel else {
                        self.stats.failed();
                        drop(completion.send(Err(WorkItemError::WorkerFailed(
                            "yielded continuation lost its persistent dispatch channel".into(),
                        ))));
                        return None;
                    };
                    match runtime.dispatch_continuation_any(routine, permit, sender) {
                        Ok(id) => Ok((id, join)),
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
            Ok((machine_id, join)) => {
                self.stats.attempted(machine_id.index());
                Some((completion, join))
            }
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
