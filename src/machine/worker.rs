use crate::machine::ReusableSender;
use crossbeam_deque::{Injector, Steal};
use std::panic::UnwindSafe;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::thread::{self, JoinHandle};

use super::MachineWorkerBootstrap;
use super::error::MachineError;
use super::identity::MachineId;
use super::representation::MachineSnapshot;

#[path = "worker/control.rs"]
mod control;
#[path = "worker/dispatch.rs"]
mod dispatch;
#[path = "worker/execution.rs"]
mod execution;

pub(super) use control::WorkerControl;
pub(super) use dispatch::{
    WorkerInjector, WorkerRunQueue, WorkerTopology, WorkerWakeChannel, WorkerWakeSignal,
};
use dispatch::{DispatchTask, WorkerCommand, command_channel};

pub(super) struct Worker {
    pub(super) id: MachineId,
    control: Arc<WorkerControl>,
    commands: ReusableSender<WorkerCommand>,
    command_gate: RwLock<()>,
    injector: Arc<Injector<DispatchTask>>,
    wake_signals: Arc<Vec<WorkerWakeSignal>>,
    next_waker: AtomicUsize,
    join: Option<JoinHandle<Result<(), MachineError>>>,
}

impl Worker {
    pub(super) fn create_injector() -> WorkerInjector {
        WorkerInjector::new()
    }

    pub(super) fn create_runqueues(count: usize) -> Vec<WorkerRunQueue> {
        (0..count).map(|_| WorkerRunQueue::new()).collect()
    }

    pub(super) fn create_topology(queues: &[WorkerRunQueue]) -> WorkerTopology {
        WorkerTopology::from_queues(queues)
    }

    pub(super) fn create_controls(count: usize) -> Vec<Arc<WorkerControl>> {
        (0..count)
            .map(|index| Arc::new(WorkerControl::new(MachineId::new(index))))
            .collect()
    }

    pub(super) fn create_wake_channels(
        controls: &[Arc<WorkerControl>],
    ) -> (Vec<WorkerWakeChannel>, Arc<Vec<WorkerWakeSignal>>) {
        let channels = controls.iter().map(|_| command_channel()).collect::<Vec<_>>();
        let signals = channels
            .iter()
            .zip(controls.iter())
            .map(|(channel, control)| WorkerWakeSignal {
                sender: channel.sender.clone(),
                pending: Arc::clone(&channel.pending),
                control: Arc::clone(control),
            })
            .collect::<Vec<_>>();
        (channels, Arc::new(signals))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn spawn(
        id: MachineId,
        bootstrap: Arc<dyn MachineWorkerBootstrap>,
        control: Arc<WorkerControl>,
        queue: WorkerRunQueue,
        topology: WorkerTopology,
        injector: WorkerInjector,
        channel: WorkerWakeChannel,
        wake_signals: Arc<Vec<WorkerWakeSignal>>,
    ) -> Result<Self, MachineError> {
        let thread_control = Arc::clone(&control);
        let stealers = topology.stealers;
        let injector = injector.0;
        let thread_injector = Arc::clone(&injector);
        let self_wake = channel.sender.clone();
        let thread_wake_signals = Arc::clone(&wake_signals);
        let join = thread::Builder::new()
            .name(format!("rust-gmp-machine-{}", id.index()))
            .spawn(move || {
                execution::run_worker(
                    id,
                    bootstrap,
                    Arc::clone(&thread_control),
                    channel.receiver,
                    queue.local,
                    thread_injector,
                    stealers,
                    channel.pending,
                    self_wake,
                    thread_wake_signals,
                )
            })
            .map_err(|source| MachineError::ThreadSpawn {
                machine_id: id,
                source,
            })?;
        Ok(Self {
            id,
            control,
            commands: channel.sender,
            command_gate: RwLock::new(()),
            injector,
            wake_signals,
            next_waker: AtomicUsize::new(0),
            join: Some(join),
        })
    }

    pub(super) fn wait_started(&self) -> Result<(), MachineError> {
        self.control.wait_started()
    }

    pub(super) fn snapshot(&self) -> Result<MachineSnapshot, MachineError> {
        self.control.snapshot()
    }

    pub(super) fn is_accepting(&self) -> Result<bool, MachineError> {
        Ok(!self.control.is_stopping()?)
    }

    pub(super) fn request_stop(&self) -> Result<(), MachineError> {
        if self.join.is_none() || !self.control.request_stop()? {
            return Ok(());
        }
        let _gate = self
            .command_gate
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.commands
            .send(WorkerCommand::Stop)
            .map_err(|error| {
                let message = match error.0 {
                    WorkerCommand::Wake => "unexpected wake command returned",
                    WorkerCommand::Stop => "unexpected stop command returned",
                };
                MachineError::WorkerChannelClosed {
                    machine_id: self.id,
                    message: format!("worker stop notification failed: {message}"),
                }
            })
    }

    fn notify_worker(&self, index: usize) -> bool {
        let Some(signal) = self.wake_signals.get(index) else {
            return false;
        };
        if signal.control.is_stopping().unwrap_or(true) {
            signal.pending.store(false, Ordering::Release);
            return false;
        }
        if signal.pending.swap(true, Ordering::AcqRel) {
            return true;
        }
        if signal.sender.send(WorkerCommand::Wake).is_ok() {
            true
        } else {
            signal.pending.store(false, Ordering::Release);
            false
        }
    }

    fn notify_target_and_peer(&self) -> Result<(), MachineError> {
        let worker_count = self.wake_signals.len();
        let target_notified = self.notify_worker(self.id.index());
        if worker_count == 1 {
            return if target_notified {
                Ok(())
            } else {
                Err(MachineError::WorkerChannelClosed {
                    machine_id: self.id,
                    message: "worker rejected its runqueue wake notification".into(),
                })
            };
        }
        let peer_offset =
            self.next_waker.fetch_add(1, Ordering::Relaxed) % (worker_count - 1);
        let peer = (self.id.index() + 1 + peer_offset) % worker_count;
        let peer_notified = self.notify_worker(peer);
        if target_notified || peer_notified {
            return Ok(());
        }
        for offset in 1..(worker_count - 1) {
            let fallback = (peer + offset) % worker_count;
            if fallback != self.id.index() && self.notify_worker(fallback) {
                return Ok(());
            }
        }
        Err(MachineError::WorkerChannelClosed {
            machine_id: self.id,
            message: "no worker accepted a runqueue wake notification".into(),
        })
    }

    pub(super) fn dispatch<F>(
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
        let (task, handle) = DispatchTask::new(self.id, routine, permit, entry);
        self.injector.push(task);
        if let Err(error) = self.notify_target_and_peer() {
            self.discard_injected_work();
            drop(handle);
            return Err(error);
        }
        Ok(handle)
    }

    pub(super) fn dispatch_continuation(
        &self,
        routine: crate::routine::Routine,
        permit: crate::routine::ExecutionPermit,
        completion: ReusableSender<crate::machine::DispatchEvent>,
    ) -> Result<(), MachineError> {
        let _gate = self
            .command_gate
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.injector.push(DispatchTask::new_continuation(
            self.id,
            routine,
            permit,
            completion,
        ));
        if let Err(error) = self.notify_target_and_peer() {
            self.discard_injected_work();
            return Err(error);
        }
        Ok(())
    }

    fn discard_injected_work(&self) {
        loop {
            match self.injector.steal() {
                Steal::Success(task) => drop(task),
                Steal::Retry => continue,
                Steal::Empty => break,
            }
        }
    }

    pub(super) fn join(&mut self) -> Result<(), MachineError> {
        let Some(join) = self.join.take() else {
            return Ok(());
        };
        match join.join() {
            Ok(result) => result,
            Err(payload) => {
                drop(payload);
                Err(MachineError::WorkerPanicked { machine_id: self.id })
            }
        }
    }

    pub(super) fn is_joinable(&self) -> bool {
        self.join.is_some()
    }
}

impl std::fmt::Debug for Worker {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Worker")
            .field("id", &self.id)
            .field("control", &self.control)
            .field("joinable", &self.join.is_some())
            .finish_non_exhaustive()
    }
}
