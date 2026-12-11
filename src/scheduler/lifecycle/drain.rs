use crate::queue::{WorkItem, WorkItemError};

use super::super::{Scheduler, SchedulerError};

impl Scheduler {
    pub(super) fn drain_pending_work(&self) -> Result<(), SchedulerError> {
        let mut first_error = None;

        loop {
            match self.admission.take_injection() {
                Ok(Some(item)) => cancel_pending_item(item),
                Ok(None) => break,
                Err(error) => {
                    first_error.get_or_insert(SchedulerError::Queue(error));
                    break;
                }
            }
        }

        let injected = self
            .runtime
            .read()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?
            .drain_injected_work();
        for item in injected {
            cancel_pending_item(item);
        }

        loop {
            match self.admission.take_global() {
                Ok(Some(item)) => cancel_pending_item(item),
                Ok(None) => break,
                Err(error) => {
                    first_error.get_or_insert(SchedulerError::Queue(error));
                    break;
                }
            }
        }

        let pending_waiting = {
            let mut waiting = self
                .waiting
                .lock()
                .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
            waiting
                .drain()
                .map(|(_, suspended)| suspended)
                .collect::<Vec<_>>()
        };
        for suspended in pending_waiting {
            let (routine, entry, completion) = match suspended.item.into_dispatch_parts() {
                Ok(parts) => parts,
                Err(item) => {
                    let routine_id = item.routine_id();
                    drop(suspended.sender);
                    drop(suspended.join);
                    let detail = match item.routine().cancel_waiting() {
                        Ok(()) => "routine cancelled".to_owned(),
                        Err(error) => format!("routine cancellation failed: {error}"),
                    };
                    drop(item);
                    eprintln!(
                        "suspended routine {} has no completion sender during shutdown: {detail}",
                        routine_id.get()
                    );
                    continue;
                }
            };
            drop(entry);
            drop(suspended.sender);
            drop(suspended.join);
            let message = match routine.cancel_waiting() {
                Ok(()) => "scheduler shut down while routine was waiting".to_owned(),
                Err(error) => format!(
                    "scheduler shut down while routine was waiting; cancellation failed: {error}"
                ),
            };
            drop(completion.send(Err(WorkItemError::Cancelled(message))));
        }

        let pending_continuations = self
            .continuations
            .drain()
            .map_err(SchedulerError::Synchronization)?;
        for item in pending_continuations {
            cancel_pending_item(item);
        }

        for processor in self.processors.iter() {
            loop {
                match processor.take_scheduled_work_item() {
                    Ok(Some(item)) => cancel_pending_item(item),
                    Ok(None) => break,
                    Err(error) => {
                        first_error.get_or_insert(SchedulerError::Processor(error));
                        break;
                    }
                }
            }
        }

        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

fn cancel_pending_item(item: WorkItem) {
    let (routine, entry, completion) = match item.into_dispatch_parts() {
        Ok(parts) => parts,
        Err(item) => {
            let routine_id = item.routine_id();
            let detail = match item.routine().discard() {
                Ok(()) => "routine discarded".to_owned(),
                Err(error) => format!("routine cancellation failed: {error}"),
            };
            drop(item);
            eprintln!(
                "pending routine {} has no completion sender during shutdown: {detail}",
                routine_id.get()
            );
            return;
        }
    };
    drop(entry);
    let message = match routine.discard() {
        Ok(()) => "scheduler shut down before dispatch".to_owned(),
        Err(error) => {
            format!("scheduler shut down before dispatch; routine cancellation failed: {error}")
        }
    };
    drop(completion.send(Err(WorkItemError::Cancelled(message))));
}
