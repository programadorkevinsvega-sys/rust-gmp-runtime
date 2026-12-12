use super::super::SchedulerShared;

use crate::machine::{DispatchEvent, MachineId, RoutineJoinError, RoutineJoinHandle};
use crate::queue::{WorkCompletionSender, WorkItem, WorkItemError};
use crate::routine::RoutineState;

impl SchedulerShared {
    pub(in crate::scheduler) fn complete_dispatch(
        &self,
        machine_id: MachineId,
        completion: WorkCompletionSender,
        join: RoutineJoinHandle,
    ) {
        #[cfg(feature = "allocation-instrumentation")]
        let _allocation_stage = crate::metrics::allocation_instrumentation::enter_scheduler_stage(
            crate::metrics::allocation_instrumentation::AllocationStage::ContinuationPublication,
        );
        let routine_id = join.routine_id();
        let worker_index = machine_id.index();
        let last_machine_id = machine_id;
        match join.recv_event() {
            Ok(DispatchEvent::Yielded(routine, sender)) => {
                let continuation =
                    WorkItem::from_continuation(routine, completion, last_machine_id);
                if let Err((item, sender, join)) =
                    self.enqueue_continuation(worker_index, continuation, sender, join)
                {
                    let (routine, entry, completion) = match item.into_dispatch_parts() {
                        Ok(parts) => parts,
                        Err(item) => {
                            let routine_id = item.routine_id();
                            drop(sender);
                            drop(join);
                            drop(item);
                            self.stats.failed();
                            eprintln!(
                                "continuation {} lost its completion sender during republish",
                                routine_id.get()
                            );
                            return;
                        }
                    };
                    self.release_continuation_claim(routine.id());
                    drop(sender);
                    drop(join);
                    drop(entry);
                    let detail = match routine.discard() {
                        Ok(()) => {
                            "continuation could not be republished (duplicate or scheduler shutdown)"
                                .to_owned()
                        }
                        Err(error) => format!(
                            "continuation republish failed and routine rollback failed: {error}"
                        ),
                    };
                    drop(completion.send(Err(WorkItemError::WorkerFailed(detail))));
                    self.stats.failed();
                } else {
                    self.notify_work_available();
                }
            }
            Ok(DispatchEvent::Waiting(routine, sender)) => {
                let id = routine.id();
                self.release_continuation_claim(id);
                let item =
                    WorkItem::from_continuation(routine.clone(), completion, last_machine_id);
                match routine.state() {
                    Ok(RoutineState::Runnable) => {
                        self.publish_awakened(worker_index, item, sender, join);
                    }
                    Ok(RoutineState::Waiting) => {
                        let mut waiting = match self.waiting.lock() {
                            Ok(waiting) => waiting,
                            Err(error) => {
                                drop(error.into_inner());
                                self.fail_suspended(
                                    item,
                                    sender,
                                    join,
                                    "waiting registry lock poisoned",
                                );
                                self.stats.failed();
                                return;
                            }
                        };
                        match waiting.entry(id) {
                            std::collections::hash_map::Entry::Occupied(_) => {
                                drop(waiting);
                                self.fail_suspended(
                                    item,
                                    sender,
                                    join,
                                    "duplicate suspended routine registration",
                                );
                                self.stats.failed();
                            }
                            std::collections::hash_map::Entry::Vacant(entry) => {
                                entry.insert(super::super::SuspendedContinuation {
                                    item,
                                    sender,
                                    join,
                                });
                                drop(waiting);

                                // A wake can race with registration. Recheck after
                                // insertion so an early-consumed notification is harmless.
                                match routine.state() {
                                    Ok(RoutineState::Runnable) => {
                                        if let Some(suspended) = self.take_waiting_suspended(id) {
                                            self.publish_awakened(
                                                worker_index,
                                                suspended.item,
                                                suspended.sender,
                                                suspended.join,
                                            );
                                        }
                                    }
                                    Ok(RoutineState::Waiting) => {}
                                    Ok(state) => {
                                        if let Some(suspended) = self.take_waiting_suspended(id) {
                                            self.fail_suspended(
                                                suspended.item,
                                                suspended.sender,
                                                suspended.join,
                                                &format!(
                                                    "registered routine entered unexpected state {state:?}"
                                                ),
                                            );
                                            self.stats.failed();
                                        }
                                    }
                                    Err(error) => {
                                        if let Some(suspended) = self.take_waiting_suspended(id) {
                                            self.fail_suspended(
                                                suspended.item,
                                                suspended.sender,
                                                suspended.join,
                                                &format!(
                                                    "registered routine state unavailable: {error}"
                                                ),
                                            );
                                            self.stats.failed();
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Ok(state) => {
                        self.fail_suspended(
                            item,
                            sender,
                            join,
                            &format!("waiting routine entered unexpected state {state:?}"),
                        );
                        self.stats.failed();
                    }
                    Err(error) => {
                        self.fail_suspended(
                            item,
                            sender,
                            join,
                            &format!("waiting routine state unavailable: {error}"),
                        );
                        self.stats.failed();
                    }
                }
            }
            Ok(DispatchEvent::Completed(result)) => {
                self.release_continuation_claim(routine_id);
                let outcome = match result {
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
            Err(error) => {
                self.release_continuation_claim(routine_id);
                self.stats.failed();
                drop(completion.send(Err(WorkItemError::WorkerFailed(error.to_string()))));
            }
        }
    }
}
