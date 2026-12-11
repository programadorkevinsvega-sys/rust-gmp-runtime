use std::any::Any;
use std::error::Error;
use std::io;

use super::{RecvError, ReusableSender, TrySendError, bounded_channel};

fn thread_panic_error(payload: Box<dyn Any + Send>) -> io::Error {
    let message = match payload.downcast::<String>() {
        Ok(message) => *message,
        Err(payload) => match payload.downcast::<&'static str>() {
            Ok(message) => (*message).to_owned(),
            Err(payload) => {
                drop(payload);
                "thread panicked with a non-string payload".to_owned()
            }
        },
    };
    io::Error::other(message)
}

#[test]
fn bounded_channel_preserves_fifo_and_drains_after_sender_drop() -> Result<(), Box<dyn Error>> {
    let (sender, receiver) = bounded_channel(2);
    sender.send(1)?;
    sender.send(2)?;
    let blocked_sender = sender.clone();
    let blocked = std::thread::spawn(move || blocked_sender.send(3));

    assert_eq!(receiver.recv()?, 1);
    assert_eq!(receiver.recv()?, 2);
    blocked.join().map_err(thread_panic_error)??;
    assert_eq!(receiver.recv()?, 3);

    drop(sender);
    assert!(matches!(receiver.recv(), Err(RecvError)));
    Ok(())
}

#[test]
fn dropping_receiver_unblocks_a_sender_waiting_for_capacity() -> Result<(), Box<dyn Error>> {
    let (sender, receiver) = bounded_channel(1);
    sender.send(1)?;
    let blocked = std::thread::spawn(move || sender.send(2));

    drop(receiver);
    let result = blocked.join().map_err(thread_panic_error)?;
    let error = match result {
        Err(error) => error,
        Ok(()) => {
            return Err(
                io::Error::other("sender unexpectedly succeeded after receiver drop").into(),
            );
        }
    };
    assert_eq!(error.0, 2);
    Ok(())
}

#[test]
fn nonblocking_send_reports_full_and_closed_channels() -> Result<(), Box<dyn Error>> {
    let (sender, receiver) = bounded_channel(1);
    sender.send(1)?;
    match sender.try_send(2) {
        Err(TrySendError::Full(2)) => {}
        Err(TrySendError::Full(value)) => {
            return Err(io::Error::other(format!("full channel returned {value}")).into());
        }
        Err(TrySendError::Closed(value)) => {
            return Err(io::Error::other(format!("open channel closed with {value}")).into());
        }
        Ok(()) => return Err(io::Error::other("full channel accepted another value").into()),
    }

    assert_eq!(receiver.recv()?, 1);
    match sender.try_send(2) {
        Ok(()) => {}
        Err(TrySendError::Full(value)) => {
            return Err(io::Error::other(format!("available channel was full for {value}")).into());
        }
        Err(TrySendError::Closed(value)) => {
            return Err(io::Error::other(format!("open channel closed with {value}")).into());
        }
    }
    assert_eq!(receiver.recv()?, 2);

    drop(receiver);
    match sender.try_send(3) {
        Err(TrySendError::Closed(3)) => {}
        Err(TrySendError::Full(value)) => {
            return Err(
                io::Error::other(format!("closed channel reported full for {value}")).into(),
            );
        }
        Err(TrySendError::Closed(value)) => {
            return Err(io::Error::other(format!("closed channel returned {value}")).into());
        }
        Ok(()) => return Err(io::Error::other("closed channel accepted a value").into()),
    }
    Ok(())
}

#[test]
fn dropping_receiver_releases_self_referential_messages_outside_the_lock()
-> Result<(), Box<dyn Error>> {
    struct SelfReferential {
        _sender: ReusableSender<SelfReferential>,
    }

    let (sender, receiver) = bounded_channel::<SelfReferential>(1);
    sender.send(SelfReferential {
        _sender: sender.clone(),
    })?;
    drop(receiver);
    Ok(())
}

#[test]
fn bounded_channel_supports_bounded_spin_before_park() -> Result<(), Box<dyn Error>> {
    let (sender, receiver) = bounded_channel(1);
    sender.send(41)?;
    assert_eq!(receiver.recv_with_spin(128)?, 41);
    Ok(())
}

#[test]
fn bounded_channel_spin_path_observes_close_without_parking() -> Result<(), Box<dyn Error>> {
    let (sender, receiver) = bounded_channel::<usize>(1);
    drop(sender);
    assert!(matches!(receiver.recv_with_spin(128), Err(RecvError)));
    Ok(())
}

#[test]
fn bounded_spin_receive_does_not_lose_or_duplicate_wakeups() -> Result<(), Box<dyn Error>> {
    const MESSAGES: usize = 10_000;
    let (sender, receiver) = bounded_channel(8);
    let producer = std::thread::spawn(move || {
        for value in 0..MESSAGES {
            sender.send(value)?;
        }
        Ok::<(), super::SendError<usize>>(())
    });

    for expected in 0..MESSAGES {
        assert_eq!(receiver.recv_with_spin(64)?, expected);
    }
    producer.join().map_err(thread_panic_error)??;
    Ok(())
}
