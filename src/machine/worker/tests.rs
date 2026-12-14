mod tests {
    use super::{MachineError, MachineId, panic_message, worker_panic_error};
    use std::any::Any;
    use std::error::Error;

    #[test]
    fn panic_message_preserves_string_payload() {
        let payload: Box<dyn Any + Send> = Box::new(String::from("worker failure"));
        assert_eq!(panic_message(payload.as_ref()), "worker failure");
    }

    #[test]
    fn panic_message_reports_non_string_payload() {
        let payload: Box<dyn Any + Send> = Box::new(42_u8);
        assert_eq!(
            panic_message(payload.as_ref()),
            "worker panicked with a non-string payload"
        );
    }

    #[test]
    fn worker_panic_uses_legacy_failure_variant_with_context() -> Result<(), Box<dyn Error>> {
        let payload: Box<dyn Any + Send> = Box::new(String::from("worker failure"));
        let error = worker_panic_error(MachineId::new(3), payload.as_ref());
        match error {
            MachineError::WorkerFailed {
                machine_id,
                message,
            } => {
                assert_eq!(machine_id.index(), 3);
                assert!(message.contains("worker failure"));
                Ok(())
            }
            other @ (MachineError::EmptyWorkerSet
            | MachineError::UnknownMachine { .. }
            | MachineError::Routine(_)
            | MachineError::WorkerChannelClosed { .. }
            | MachineError::DispatchRejected { .. }
            | MachineError::ThreadSpawn { .. }
            | MachineError::StartupCleanup { .. }
            | MachineError::ControlPoisoned { .. }
            | MachineError::WorkerPanicked { .. }) => Err(other.into()),
        }
    }
}
