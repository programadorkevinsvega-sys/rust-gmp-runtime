use crate::machine::{MachineError, ReusableSender};
use crate::queue::{WorkEntry, WorkItem};
use std::panic::UnwindSafe;

use super::Worker;

impl Worker {
    pub(in crate::machine) fn dispatch<F>(
        &self,
        routine: crate::routine::Routine,
        permit: crate::routine::ExecutionPermit,
        entry: F,
    ) -> Result<crate::machine::RoutineJoinHandle, MachineError>
    where
        F: FnOnce() + Send + UnwindSafe + 'static,
    {
        let _gate = self
            .command_gate
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (completion, receiver) = crate::machine::bounded_channel(1);
        let routine_id = routine.id();
        let item = WorkItem::for_machine_dispatch(
            self.id,
            routine,
            Some(Box::new(entry) as WorkEntry),
            permit,
            completion,
        );
        let handle = crate::machine::RoutineJoinHandle::new(self.id, routine_id, receiver);
        self.injector.push(item);
        if let Err(error) = self.notify_target_and_peer() {
            self.discard_injected_work();
            drop(handle);
            return Err(error);
        }
        Ok(handle)
    }

    pub(in crate::machine) fn dispatch_continuation(
        &self,
        routine: crate::routine::Routine,
        permit: crate::routine::ExecutionPermit,
        completion: ReusableSender<crate::machine::DispatchEvent>,
    ) -> Result<(), MachineError> {
        let _gate = self
            .command_gate
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.injector.push(WorkItem::for_machine_dispatch(
            self.id, routine, None, permit, completion,
        ));
        if let Err(error) = self.notify_target_and_peer() {
            self.discard_injected_work();
            return Err(error);
        }
        Ok(())
    }
}
