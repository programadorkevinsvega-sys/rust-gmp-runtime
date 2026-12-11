use std::sync::PoisonError;
use std::sync::atomic::Ordering;

use super::{Worker, WorkerCommand};
use crate::machine::{MachineError, identity::MachineId};

impl Worker {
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

    pub(super) fn notify_target_and_peer(&self) -> Result<(), MachineError> {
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
        let peer_offset = self.next_waker.fetch_add(1, Ordering::Relaxed) % (worker_count - 1);
        let peer = (self.id.index() + 1 + peer_offset) % worker_count;
        if target_notified || self.notify_worker(peer) {
            return Ok(());
        }
        for offset in 1..worker_count {
            let fallback = (peer + offset) % worker_count;
            if fallback != self.id.index() && self.notify_worker(fallback) {
                return Ok(());
            }
        }
        Err(MachineError::WorkerChannelClosed {
            machine_id: MachineId::new(self.id.index()),
            message: "no worker accepted a runqueue wake notification".into(),
        })
    }

    pub(in crate::machine) fn notify_all_workers(&self) -> Result<(), MachineError> {
        let worker_count = self.wake_signals.len();
        if worker_count == 0 {
            return Err(MachineError::WorkerChannelClosed {
                machine_id: self.id,
                message: "no worker accepted a runqueue wake notification".into(),
            });
        }
        let start = self.next_waker.fetch_add(1, Ordering::Relaxed) % worker_count;
        let mut notified = false;
        for offset in 0..worker_count {
            let index = (start + offset) % worker_count;
            notified |= self.notify_worker(index);
        }
        if notified {
            Ok(())
        } else {
            Err(MachineError::WorkerChannelClosed {
                machine_id: self.id,
                message: "no worker accepted a runqueue wake notification".into(),
            })
        }
    }

    pub(super) fn discard_injected_work(&self) {
        let mut guard = self
            .injector
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        while let Some(task) = guard.pop_front() {
            drop(task);
        }
    }
}
