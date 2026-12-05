//! Queue selection, bounded stealing, and one-shot dispatch policy.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use crate::machine::{DispatchEvent, MachineId, RoutineJoinError, RoutineJoinHandle};
use crate::metrics::QueueSource;
use crate::queue::{WorkCompletionSender, WorkItem, WorkItemError};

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
                        if let Some(item) = victim
                            .steal_work_item()
                            .map_err(SchedulerError::Processor)?
                        {
                            let machine_id = self.machine_ids[local_index];
                            self.stats.selected(QueueSource::Stealing);
                            return Ok(Some((item, machine_id)));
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
                if is_continuation { self.release_continuation_claim(routine_id); }
                self.stats.failed();
                drop(completion.send(Err(WorkItemError::WorkerFailed(format!(
                    "routine {} could not be claimed: {error}",
                    routine_id.get()
                )))));
                return None;
            }
        };
        let wake_sender = self.wake_sender.clone();
        let lifecycle = Arc::clone(&self.lifecycle);
        let work_available = Arc::clone(&self.work_available);
        let wake_pending = Arc::clone(&self.wake_pending);
        let notifier = crate::routine::WakeNotifier::new(move |id| {
            let lifecycle = lifecycle.lock().map_err(|error| format!("scheduler lifecycle lock poisoned: {error}"))?;
            if lifecycle.closed { return Err("scheduler is shut down".into()); }
            wake_sender.send(id).map_err(|_| "scheduler wake channel is closed".to_owned())?;
            wake_pending.store(true, std::sync::atomic::Ordering::Release);
            work_available.notify_one();
            drop(lifecycle);
            Ok(())
        });
        if let Err(error) = routine.install_wake_notifier(notifier) {
            self.stats.failed();
            drop(completion.send(Err(WorkItemError::WorkerFailed(format!(
                "routine {} could not register scheduler wakeup: {error}",
                routine_id.get()
            )))));
            return None;
        }
        let continuation_channel = if is_continuation {
            self.take_continuation_channel(routine_id)
        } else {
            None
        };
        if is_continuation && continuation_channel.is_none() {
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
                    let (sender, join) = continuation_channel.expect("checked above");
                    match runtime.dispatch_continuation_to(machine_id, routine, permit, sender) {
                        Ok(()) => Ok(join),
                        Err(error) => Err(error),
                    }
                }
            },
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

    fn enqueue_continuation(
        &self,
        item: WorkItem,
        sender: std::sync::mpsc::Sender<DispatchEvent>,
        join: RoutineJoinHandle,
    ) -> Result<(), (WorkItem, std::sync::mpsc::Sender<DispatchEvent>, RoutineJoinHandle)> {
        let id = item.routine_id();
        let _lifecycle = match self.lifecycle.lock() {
            Ok(lifecycle) => lifecycle,
            Err(error) => { drop(error.into_inner()); return Err((item, sender, join)); }
        };
        if _lifecycle.closed { return Err((item, sender, join)); }
        let mut queue = match self.continuations.lock() {
            Ok(queue) => queue,
            Err(error) => { drop(error.into_inner()); return Err((item, sender, join)); }
        };
        if !queue.ids.insert(id) { return Err((item, sender, join)); }
        queue.channels.insert(id, (sender, join));
        queue.items.push_back(item);
        Ok(())
    }

    fn take_continuation(&self) -> Result<Option<WorkItem>, SchedulerError> {
        let mut queue = self.continuations.lock().map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
        let Some(item) = queue.items.pop_front() else { return Ok(None); };
        Ok(Some(item))
    }
    fn release_continuation_claim(&self, id: crate::routine::RoutineId) {
        if let Ok(mut queue) = self.continuations.lock() {
            queue.ids.remove(&id);
            queue.channels.remove(&id);
        }
    }

    fn take_continuation_channel(
        &self,
        id: crate::routine::RoutineId,
    ) -> Option<(std::sync::mpsc::Sender<DispatchEvent>, RoutineJoinHandle)> {
        let mut queue = self.continuations.lock().ok()?;
        queue.ids.remove(&id);
        queue.channels.remove(&id)
    }

    fn fail_suspended(&self, item: WorkItem, sender: std::sync::mpsc::Sender<DispatchEvent>, join: RoutineJoinHandle, message: &str) {
        let (routine, entry, completion) = item.into_dispatch_parts();
        drop(entry); drop(sender); drop(join);
        let detail = match routine.cancel_waiting() {
            Ok(()) => message.to_owned(),
            Err(error) => format!("{message}; cancellation failed: {error}"),
        };
        drop(completion.send(Err(WorkItemError::WorkerFailed(detail))));
    }

    pub(super) fn process_wakeups(&self) -> Result<(), SchedulerError> {
        self.wake_pending.swap(false, std::sync::atomic::Ordering::AcqRel);
        let ids = {
            let receiver = self.wake_receiver.lock().map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
            receiver.try_iter().collect::<Vec<_>>()
        };
        for id in ids {
            let suspended = self.waiting.lock()
                .map_err(|error| SchedulerError::Synchronization(error.to_string()))?
                .remove(&id);
            if let Some(suspended) = suspended {
                if let Err((item, sender, join)) = self.enqueue_continuation(suspended.item, suspended.sender, suspended.join) {
                    self.fail_suspended(item, sender, join, "woken continuation could not be published");
                    self.stats.failed();
                } else { self.work_available.notify_one(); }
            }
        }
        Ok(())
    }

    fn select_machine(&self) -> MachineId {
        let index = self.next_machine.fetch_add(1, Ordering::Relaxed) % self.machine_ids.len();
        self.machine_ids[index]
    }
}
