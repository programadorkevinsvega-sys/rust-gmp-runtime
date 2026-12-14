use std::sync::atomic::Ordering;
use std::sync::mpsc::TryRecvError;

use crate::routine::RoutineId;

use super::super::{SchedulerError, SchedulerShared};

impl SchedulerShared {
    pub(in crate::scheduler) fn process_wakeups(
        &self,
        worker_index: usize,
    ) -> Result<(), SchedulerError> {
        let receiver = self
            .wake_receiver
            .lock()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
        loop {
            let id = match receiver.try_recv() {
                Ok(id) => id,
                Err(TryRecvError::Disconnected) => {
                    return Err(SchedulerError::Synchronization(
                        "wake notification channel disconnected".into(),
                    ));
                }
                Err(TryRecvError::Empty) => {
                    let work_guard = self
                        .work_lock
                        .lock()
                        .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
                    match receiver.try_recv() {
                        Ok(id) => {
                            drop(work_guard);
                            id
                        }
                        Err(TryRecvError::Disconnected) => {
                            return Err(SchedulerError::Synchronization(
                                "wake notification channel disconnected".into(),
                            ));
                        }
                        Err(TryRecvError::Empty) => {
                            self.wake_pending.store(false, Ordering::Release);
                            return Ok(());
                        }
                    }
                }
            };
            self.publish_wakeup(worker_index, id);
        }
    }

    fn publish_wakeup(&self, worker_index: usize, id: RoutineId) {
        let Some(suspended) = self.take_waiting_suspended(id) else {
            return;
        };
        if let Err((item, sender, join)) = self.enqueue_continuation(
            worker_index,
            suspended.item,
            suspended.sender,
            suspended.join,
        ) {
            self.fail_suspended(
                item,
                sender,
                join,
                "woken continuation could not be published",
            );
            self.stats.failed();
        } else {
            self.notify_work_available();
        }
    }
}
