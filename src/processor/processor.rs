use super::ProcessorError;
use super::id::ProcessorId;
use std::marker::PhantomData;
use std::sync::{Mutex, MutexGuard};
use std::thread::{self, ThreadId};

/// Current association state of a Processor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessorState {
    /// Available for association with one worker thread.
    Unowned,
    /// Temporarily associated with the identified OS thread.
    Owned {
        /// OS thread currently holding the Processor binding.
        thread_id: ThreadId,
    },
}

#[derive(Debug)]
struct ProcessorInner {
    owner: Option<ThreadId>,
}

/// Logical P resource bound to one native worker thread.
///
/// Scheduler owns admission; the Machine worker owns its runqueue, ingress and
/// dispatch loop. Processor carries only the one-to-one worker binding and does
/// not maintain a second queue or expose an alternative dispatch path.
#[derive(Debug)]
pub struct Processor {
    id: ProcessorId,
    inner: Mutex<ProcessorInner>,
}

impl Processor {
    pub(super) fn new(id: ProcessorId) -> Self {
        Self {
            id,
            inner: Mutex::new(ProcessorInner { owner: None }),
        }
    }

    /// Returns this Processor's pool-local identifier.
    pub fn id(&self) -> ProcessorId {
        self.id
    }

    /// Returns the current association state.
    ///
    /// # Errors
    /// Returns an error if the Processor lock is poisoned.
    pub fn state(&self) -> Result<ProcessorState, ProcessorError> {
        let inner = self.lock_inner()?;
        Ok(match inner.owner {
            Some(thread_id) => ProcessorState::Owned { thread_id },
            None => ProcessorState::Unowned,
        })
    }

    /// Exclusively associates this Processor with the calling OS worker thread.
    ///
    /// The returned lease is not Send and must be dropped by the owning thread.
    ///
    /// # Errors
    /// Returns an error if another binding exists or the Processor lock is poisoned.
    pub fn bind_current(&self) -> Result<ProcessorBinding<'_>, ProcessorError> {
        let owner = thread::current().id();
        let mut inner = self.lock_inner()?;
        if inner.owner.is_some() {
            return Err(ProcessorError::AlreadyOwned);
        }
        inner.owner = Some(owner);
        drop(inner);
        Ok(ProcessorBinding {
            processor: self,
            owner,
            not_send: PhantomData,
        })
    }

    fn lock_inner(&self) -> Result<MutexGuard<'_, ProcessorInner>, ProcessorError> {
        self.inner
            .lock()
            .map_err(|error| ProcessorError::LockPoisoned(error.to_string()))
    }

    fn release(&self, owner: ThreadId) -> Result<(), ProcessorError> {
        let mut inner = self.lock_inner()?;
        if inner.owner != Some(owner) || owner != thread::current().id() {
            return Err(ProcessorError::NotOwner);
        }
        inner.owner = None;
        Ok(())
    }
}

/// Thread-bound lease proving a Machine worker owns its corresponding Processor.
#[derive(Debug)]
pub struct ProcessorBinding<'processor> {
    processor: &'processor Processor,
    owner: ThreadId,
    not_send: PhantomData<*mut ()>,
}

impl ProcessorBinding<'_> {
    /// Returns the bound Processor.
    pub fn processor(&self) -> &Processor {
        self.processor
    }
}

impl Drop for ProcessorBinding<'_> {
    fn drop(&mut self) {
        if let Err(error) = self.processor.release(self.owner) {
            eprintln!(
                "fatal: could not release Processor {}: {error}",
                self.processor.id.index()
            );
            std::process::abort();
        }
    }
}
