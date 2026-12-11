use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard};

use crate::machine::{MachineError, MachineId, MachineWorkerWorkSource, WorkerQueueSource};
use crate::queue::WorkItem;
use crate::routine::RoutineId;

pub(super) struct StealingWorkSource {
    owner: MachineId,
    items: Mutex<VecDeque<WorkItem>>,
    completed: Mutex<Vec<RoutineId>>,
    failures: Mutex<Vec<String>>,
    selection_requests: Mutex<Vec<MachineId>>,
}

impl StealingWorkSource {
    pub(super) fn new(owner: MachineId, items: VecDeque<WorkItem>) -> Self {
        Self {
            owner,
            items: Mutex::new(items),
            completed: Mutex::new(Vec::new()),
            failures: Mutex::new(Vec::new()),
            selection_requests: Mutex::new(Vec::new()),
        }
    }

    pub(super) fn completed_count(&self) -> Result<usize, MachineError> {
        Ok(self.lock(self.owner, &self.completed)?.len())
    }

    pub(super) fn failures(&self) -> Result<Vec<String>, MachineError> {
        Ok(self.lock(self.owner, &self.failures)?.clone())
    }

    pub(super) fn selection_requests(&self) -> Result<Vec<MachineId>, MachineError> {
        Ok(self.lock(self.owner, &self.selection_requests)?.clone())
    }

    fn lock<'a, T>(
        &self,
        machine_id: MachineId,
        mutex: &'a Mutex<T>,
    ) -> Result<MutexGuard<'a, T>, MachineError> {
        mutex.lock().map_err(|error| MachineError::WorkerFailed {
            machine_id,
            message: format!("stealing test source lock poisoned: {error}"),
        })
    }
}

impl MachineWorkerWorkSource for StealingWorkSource {
    fn prepare_selection(&self, machine_id: MachineId) -> Result<(), MachineError> {
        self.lock(machine_id, &self.selection_requests)?
            .push(machine_id);
        Ok(())
    }

    fn fill_runqueue(
        &self,
        machine_id: MachineId,
        source: WorkerQueueSource,
        output: &mut VecDeque<WorkItem>,
        limit: usize,
    ) -> Result<usize, MachineError> {
        if machine_id != self.owner || source != WorkerQueueSource::ProcessorLocal {
            return Ok(0);
        }
        let mut items = self.lock(machine_id, &self.items)?;
        let mut filled = 0usize;
        while filled < limit {
            let Some(item) = items.pop_front() else {
                break;
            };
            output.push_back(item);
            filled += 1;
        }
        Ok(filled)
    }

    fn dispatch_completed(
        &self,
        machine_id: MachineId,
        routine_id: RoutineId,
    ) -> Result<(), MachineError> {
        self.lock(machine_id, &self.completed)?.push(routine_id);
        Ok(())
    }

    fn record_failure(&self, machine_id: MachineId, message: String) -> Result<(), MachineError> {
        self.lock(machine_id, &self.failures)?.push(message);
        Ok(())
    }

    fn has_work(&self, machine_id: MachineId) -> Result<bool, MachineError> {
        if machine_id != self.owner {
            return Ok(false);
        }
        Ok(!self.lock(machine_id, &self.items)?.is_empty())
    }
}
