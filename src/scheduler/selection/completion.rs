use crate::machine::{DispatchEvent, RoutineJoinError, RoutineJoinHandle};
use crate::queue::{WorkCompletionSender, WorkItem, WorkItemError};

use super::super::{Scheduler, SchedulerError, SuspendedContinuation};

impl Scheduler {
    pub(super) fn complete_dispatch(
        &self,
        completion: WorkCompletionSender,
        join: RoutineJoinHandle,
    ) {
        match join.recv_event() {
            Ok(DispatchEvent::Yielded(routine, sender)) => {
                let continuation = WorkItem::from_continuation(routine, completion);
                if let Err((item, sender, join)) = self.enqueue_continuation(continuation, sender, join) {
                    let (routine, entry, completion) = item.into_dispatch_parts();
                    drop(sender);
                    drop(join);
                    drop(entry);
                    let detail = match routine.discard() {
                        Ok(()) => "continuation could not be republished (duplicate or scheduler shutdown)".to_owned(),
                        Err(error) => format!("continuation republish failed and routine rollback failed: {error}"),
                    };
                    drop(completion.send(Err(WorkItemError::WorkerFailed(detail))));
                    self.stats.failed();
                } else {
                    self.work_available.notify_one();
                }
            }
            Ok(DispatchEvent::Waiting(routine, sender)) => {
                let id = routine.id();
                let item = WorkItem::from_continuation(routine.clone(), completion);
                match routine.state() {
                    Ok(crate::routine::RoutineState::Runnable) => {
                        if let Err((item, sender, join)) = self.enqueue_continuation(item, sender, join) {
                            self.fail_suspended(item, sender, join, "awakened continuation could not be queued");
                        } else { self.work_available.notify_one(); }
                    }
                    Ok(crate::routine::RoutineState::Waiting) => {
                        let mut waiting = match self.waiting.lock() {
                            Ok(waiting) => waiting,
                            Err(error) => {
                                drop(error.into_inner());
                                self.fail_suspended(item, sender, join, "waiting registry lock poisoned");
                                self.stats.failed();
                                return;
                            }
                        };
                        if waiting.contains_key(&id) {
                            drop(waiting);
                            self.fail_suspended(item, sender, join, "duplicate suspended routine registration");
                            self.stats.failed();
                        } else {
                            waiting.insert(id, super::SuspendedContinuation { item, sender, join });
                            drop(waiting);

                            // A wake can race between the state check above and
                            // registry insertion. Reconcile after publication so
                            // consuming its channel notification early cannot lose it.
                            if matches!(routine.state(), Ok(crate::routine::RoutineState::Runnable)) {
                                let suspended = self.waiting.lock()
                                    .map_err(|error| error.to_string())
                                    .ok()
                                    .and_then(|mut waiting| waiting.remove(&id));
                                if let Some(suspended) = suspended {
                                    if let Err((item, sender, join)) = self.enqueue_continuation(
                                        suspended.item, suspended.sender, suspended.join,
                                    ) {
                                        self.fail_suspended(item, sender, join, "raced wake could not be published");
                                        self.stats.failed();
                                    } else {
                                        self.work_available.notify_one();
                                    }
                                }
                            }
                        }
                    }
                    Ok(state) => {
                        self.fail_suspended(item, sender, join, &format!("waiting routine entered unexpected state {state:?}"));
                        self.stats.failed();
                    }
                    Err(error) => {
                        self.fail_suspended(item, sender, join, &format!("waiting routine state unavailable: {error}"));
                        self.stats.failed();
                    }
                }
            }
            Ok(DispatchEvent::Completed(result)) => {
                let outcome = match result {
                    Ok(()) => Ok(()),
                    Err(RoutineJoinError::Execution(error)) => Err(WorkItemError::Execution(error)),
                    Err(error @ RoutineJoinError::WorkerFailed { .. }) | Err(error @ RoutineJoinError::CompletionLost { .. }) => Err(WorkItemError::WorkerFailed(error.to_string())),
                };
                if outcome.is_ok() { self.stats.completed(); } else { self.stats.failed(); }
                drop(completion.send(outcome));
            }
            Err(error) => {
                self.stats.failed();
                drop(completion.send(Err(WorkItemError::WorkerFailed(error.to_string()))));
            }
        }
    }

}
