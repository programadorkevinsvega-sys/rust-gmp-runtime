use std::cell::Cell;

use crate::machine::{MachineError, MachineId};

thread_local! {
    static CURRENT_MACHINE_ID: Cell<Option<MachineId>> = const { Cell::new(None) };
}

fn register_current_machine(id: MachineId) -> Result<(), MachineError> {
    CURRENT_MACHINE_ID.with(|current| match current.get() {
        Some(previous) => Err(MachineError::WorkerFailed {
            machine_id: id,
            message: format!(
                "worker thread already registered as Machine {}",
                previous.index()
            ),
        }),
        None => {
            current.set(Some(id));
            Ok(())
        }
    })
}

fn current_machine_id() -> Option<MachineId> {
    CURRENT_MACHINE_ID.with(Cell::get)
}

