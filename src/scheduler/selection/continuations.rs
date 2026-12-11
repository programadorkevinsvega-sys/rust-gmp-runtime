use crate::machine::{DispatchEvent, ReusableSender, RoutineJoinHandle};
use crate::queue::{WorkItem, WorkItemError};

use super::super::{SchedulerError, SchedulerShared, SuspendedContinuation};

impl SchedulerShared {
    pub(super) fn enqueue_continuation(
        &self,
        _worker_index: usize,
        item: WorkItem,
        sender: ReusableSender<DispatchEvent>,
        join: RoutineJoinHandle,
    ) -> Result<(), (WorkItem, ReusableSender<DispatchEvent>, RoutineJoinHandle)> {
        let id = item.routine_id();
        let _lifecycle = match self.lifecycle.lock() {
            Ok(lifecycle) => lifecycle,
            Err(error) => {
                drop(error.into_inner());
                return Err((item, sender, join));
            }
        };
        if _lifecycle.closed {
            return Err((item, sender, join));
        }
        // Continuation placement is round-robin, not owner-affine. A yielded
        // routine must not wait behind work accumulated on its previous worker.
        let shard_index = self.continuations.next_publication_shard();
        let Some(shard) = self.continuations.items.get(shard_index) else {
            return Err((item, sender, join));
        };
        let mut items = match shard.lock() {
            Ok(items) => items,
            Err(error) => {
                drop(error.into_inner());
                return Err((item, sender, join));
            }
        };
        let mut entries = match self.continuations.entries.lock() {
            Ok(entries) => entries,
            Err(error) => {
                drop(error.into_inner());
                return Err((item, sender, join));
            }
        };
        match entries.get_mut(&id) {
            Some(entry) if !entry.queued && entry.join.is_none() => {
                // Reuse the registry node and its HashMap allocation across resumes.
                entry.sender = sender;
                entry.join = Some(join);
                entry.queued = true;
            }
            Some(_) => return Err((item, sender, join)),
            None => {
                entries.insert(
                    id,
                    super::super::ContinuationEntry {
                        sender,
                        join: Some(join),
                        queued: true,
                    },
                );
            }
        }
        items.push_back(item);
        Ok(())
    }

    pub(super) fn take_continuation(
        &self,
        worker_index: usize,
    ) -> Result<Option<WorkItem>, SchedulerError> {
        let shard_count = self.continuations.items.len();
        if shard_count == 0 {
            return Err(SchedulerError::Synchronization(
                "worker continuation shards are missing".into(),
            ));
        }

        // Shards are publication partitions, not execution-affinity queues.
        // Every worker scans all shards, starting with its next peer's shard.
        let start = (worker_index + 1) % shard_count;
        for offset in 0..shard_count {
            let shard_index = (start + offset) % shard_count;
            let shard = &self.continuations.items[shard_index];
            let mut items = shard
                .lock()
                .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
            let Some(item) = items.front() else {
                continue;
            };
            let id = item.routine_id();
            let mut entries = self
                .continuations
                .entries
                .lock()
                .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
            let Some(entry) = entries.get_mut(&id) else {
                return Err(SchedulerError::Synchronization(
                    "queued continuation has no registry entry".into(),
                ));
            };
            if !entry.queued || entry.join.is_none() {
                return Err(SchedulerError::Synchronization(
                    "queued continuation registry state is inconsistent".into(),
                ));
            }
            entry.queued = false;
            return Ok(items.pop_front());
        }
        Ok(None)
    }

    pub(in crate::scheduler) fn release_continuation_claim(&self, id: crate::routine::RoutineId) {
        if let Ok(mut entries) = self.continuations.entries.lock() {
            entries.remove(&id);
        }
    }

    pub(in crate::scheduler) fn take_continuation_channel(
        &self,
        id: crate::routine::RoutineId,
    ) -> Option<(ReusableSender<DispatchEvent>, RoutineJoinHandle)> {
        let mut entries = self.continuations.entries.lock().ok()?;
        let entry = entries.get_mut(&id)?;
        let join = entry.join.take()?;
        Some((entry.sender.clone(), join))
    }

    pub(super) fn take_waiting_suspended(
        &self,
        id: crate::routine::RoutineId,
    ) -> Option<SuspendedContinuation> {
        match self.waiting.lock() {
            Ok(mut waiting) => waiting.remove(&id),
            Err(error) => {
                let mut waiting = error.into_inner();
                let suspended = waiting.remove(&id);
                drop(waiting);
                self.stats.failed();
                suspended
            }
        }
    }

    pub(super) fn fail_suspended(
        &self,
        item: WorkItem,
        sender: ReusableSender<DispatchEvent>,
        join: RoutineJoinHandle,
        message: &str,
    ) {
        let (routine, entry, completion) = match item.into_dispatch_parts() {
            Ok(parts) => parts,
            Err(item) => {
                let routine_id = item.routine_id();
                drop(sender);
                drop(join);
                let detail = match item.routine().cancel_waiting() {
                    Ok(()) => message.to_owned(),
                    Err(error) => format!("{message}; cancellation failed: {error}"),
                };
                drop(item);
                self.stats.failed();
                eprintln!(
                    "suspended routine {} has no completion sender: {detail}",
                    routine_id.get()
                );
                return;
            }
        };
        drop(entry);
        drop(sender);
        drop(join);
        let detail = match routine.cancel_waiting() {
            Ok(()) => message.to_owned(),
            Err(error) => format!("{message}; cancellation failed: {error}"),
        };
        drop(completion.send(Err(WorkItemError::WorkerFailed(detail))));
    }

    pub(super) fn publish_awakened(
        &self,
        worker_index: usize,
        item: WorkItem,
        sender: ReusableSender<DispatchEvent>,
        join: RoutineJoinHandle,
    ) {
        if let Err((item, sender, join)) =
            self.enqueue_continuation(worker_index, item, sender, join)
        {
            self.fail_suspended(
                item,
                sender,
                join,
                "awakened continuation could not be queued",
            );
            self.stats.failed();
        } else {
            self.notify_work_available();
        }
    }
}
