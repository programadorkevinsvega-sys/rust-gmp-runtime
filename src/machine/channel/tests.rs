use super::{RecvError, ReusableSender, bounded_channel};

#[test]
fn bounded_channel_preserves_fifo_and_drains_after_sender_drop() {
    let (sender, receiver) = bounded_channel(2);
    sender.send(1).expect("first send");
    sender.send(2).expect("second send");
    let blocked_sender = sender.clone();
    let blocked = std::thread::spawn(move || blocked_sender.send(3));

    assert_eq!(receiver.recv().expect("first receive"), 1);
    assert_eq!(receiver.recv().expect("second receive"), 2);
    blocked.join().expect("sender thread").expect("third send");
    assert_eq!(receiver.recv().expect("third receive"), 3);

    drop(sender);
    assert!(matches!(receiver.recv(), Err(RecvError)));
}

#[test]
fn dropping_receiver_unblocks_a_sender_waiting_for_capacity() {
    let (sender, receiver) = bounded_channel(1);
    sender.send(1).expect("fill queue");
    let blocked = std::thread::spawn(move || sender.send(2));

    drop(receiver);
    let error = blocked
        .join()
        .expect("sender thread")
        .expect_err("closed receiver");
    assert_eq!(error.0, 2);
}

#[test]
fn dropping_receiver_releases_self_referential_messages_outside_the_lock() {
    struct SelfReferential {
        _sender: ReusableSender<SelfReferential>,
    }

    let (sender, receiver) = bounded_channel::<SelfReferential>(1);
    sender
        .send(SelfReferential {
            _sender: sender.clone(),
        })
        .expect("enqueue sender clone");
    drop(receiver);
}

#[test]
fn bounded_channel_supports_bounded_spin_before_park() {
    let (sender, receiver) = bounded_channel(1);
    sender.send(41).expect("enqueue before receive");
    assert_eq!(receiver.recv_with_spin(128).expect("spinning receive"), 41);
}

#[test]
fn bounded_channel_spin_path_observes_close_without_parking() {
    let (sender, receiver) = bounded_channel::<usize>(1);
    drop(sender);
    assert!(matches!(receiver.recv_with_spin(128), Err(RecvError)));
}

#[test]
fn bounded_spin_receive_does_not_lose_or_duplicate_wakeups() {
    const MESSAGES: usize = 10_000;
    let (sender, receiver) = bounded_channel(8);
    let producer = std::thread::spawn(move || {
        for value in 0..MESSAGES {
            sender.send(value).expect("send stress message");
        }
    });

    for expected in 0..MESSAGES {
        assert_eq!(
            receiver.recv_with_spin(64).expect("receive stress message"),
            expected
        );
    }
    producer.join().expect("producer thread");
}
