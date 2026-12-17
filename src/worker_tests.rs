use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

use crate::{domain::Scope, error::Error, worker::Worker};

#[test]
fn replacing_load_cancels_active_and_coalesces_pending_requests() {
    let (started, seen) = mpsc::channel();
    let (unblock, blocked) = mpsc::channel();
    let mut worker = Worker::new(move |scope: Scope, cancellation| {
        started.send(scope.clone()).unwrap();
        if scope == Scope::Head {
            blocked.recv_timeout(Duration::from_secs(2)).unwrap();
            assert!(cancellation.is_cancelled());
            return Err(Error::Cancelled);
        }
        Ok(scope)
    })
    .unwrap();

    let stale = worker.request(Scope::Head);
    assert_eq!(
        seen.recv_timeout(Duration::from_secs(2)).unwrap(),
        Scope::Head
    );
    let skipped = worker.request(Scope::Branch("skipped".into()));
    let latest = worker.request(Scope::All);
    assert!(stale < skipped && skipped < latest);
    unblock.send(()).unwrap();
    assert_eq!(
        seen.recv_timeout(Duration::from_secs(2)).unwrap(),
        Scope::All
    );

    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if let Some((generation, result)) = worker.take() {
            assert_eq!(generation, latest);
            assert_eq!(result.unwrap(), Scope::All);
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
}

#[test]
fn dropping_worker_cancels_and_joins_an_active_request() {
    let (started, seen) = mpsc::channel();
    let (finished, joined) = mpsc::channel();
    let mut worker = Worker::new(move |_, cancellation| {
        started.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while !cancellation.is_cancelled() {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        finished.send(()).unwrap();
        Err::<(), _>(Error::Cancelled)
    })
    .unwrap();
    worker.request(Scope::Head);
    seen.recv_timeout(Duration::from_secs(2)).unwrap();
    drop(worker);
    assert!(joined.try_recv().is_ok());
}
