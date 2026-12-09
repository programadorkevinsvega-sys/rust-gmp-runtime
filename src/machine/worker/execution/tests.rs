use super::*;
    use crate::machine::DispatchEvent;
    use crate::machine::worker::control::WorkerControl;
    use crate::routine::{ExecutionPermit, Routine, RoutineMetadata, RoutineState};
    use crate::stack::{StackConfig, StackManager};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn worker_returns_a_yielded_continuation_without_completing_it()
    -> Result<(), Box<dyn std::error::Error>> {
        let stacks = StackManager::new(StackConfig::new(64 * 1024)?)?;
        let routine = Routine::new(&stacks, RoutineMetadata::new())?;
        routine.publish()?;
        let permit = routine.try_start()?;
        let executions = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&executions);
        let (task, join) =
            DispatchTask::new(MachineId::new(0), routine.clone(), permit, move || {
                observed.fetch_add(1, Ordering::SeqCst);
                ExecutionPermit::yield_current().expect("cooperative yield");
                observed.fetch_add(1, Ordering::SeqCst);
            });
        let control = WorkerControl::new(MachineId::new(0));
        execute_task(
            task,
            MachineId::new(0),
            &control,
            thread::current().id(),
            Some(MachineId::new(0)),
        )?;
        match join.recv_event()? {
            DispatchEvent::Yielded(suspended, _sender) => assert_eq!(suspended.id(), routine.id()),
            DispatchEvent::Waiting(_, _) => return Err("yield was reported as waiting".into()),
            DispatchEvent::Completed(_) => {
                return Err("yield was reported as terminal completion".into());
            }
        }
        assert_eq!(executions.load(Ordering::SeqCst), 1);
        assert_eq!(routine.state()?, RoutineState::Runnable);
        Ok(())
    }
