use std::{
    io,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread::{self, JoinHandle},
};

use crate::{error::Error, git::process::Cancellation};

struct Request<Q> {
    generation: u64,
    query: Q,
    cancellation: Cancellation,
}

type ResultSlot<T> = Option<(u64, Result<T, Error>)>;

struct State<Q, T> {
    generation: u64,
    cancel: Cancellation,
    next: Option<Request<Q>>,
    result: ResultSlot<T>,
    stopped: bool,
}

struct Shared<Q, T> {
    state: Mutex<State<Q, T>>,
    wake: Condvar,
}

impl<Q, T> Shared<Q, T> {
    fn state(&self) -> MutexGuard<'_, State<Q, T>> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

pub(crate) struct Worker<Q, T> {
    shared: Arc<Shared<Q, T>>,
    thread: Option<JoinHandle<()>>,
}

impl<Q: Send + 'static, T: Send + 'static> Worker<Q, T> {
    pub(crate) fn new(
        load: impl Fn(Q, &Cancellation) -> Result<T, Error> + Send + 'static,
    ) -> io::Result<Self> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                generation: 0,
                cancel: Cancellation::default(),
                next: None,
                result: None,
                stopped: false,
            }),
            wake: Condvar::new(),
        });
        let state = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("git-graph-loader".into())
            .spawn(move || {
                loop {
                    let request = {
                        let mut guard = state
                            .wake
                            .wait_while(state.state(), |s| !s.stopped && s.next.is_none())
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        if guard.stopped {
                            break;
                        }
                        guard.next.take().expect("worker woke with a request")
                    };
                    let result = load(request.query, &request.cancellation);
                    let mut guard = state.state();
                    if !guard.stopped
                        && request.generation == guard.generation
                        && !request.cancellation.is_cancelled()
                    {
                        guard.result = Some((request.generation, result));
                    }
                }
            })?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    pub(crate) fn request(&mut self, query: Q) -> u64 {
        let mut state = self.shared.state();
        state.cancel.cancel();
        state.generation += 1;
        state.cancel = Cancellation::default();
        state.next = Some(Request {
            generation: state.generation,
            query,
            cancellation: state.cancel.clone(),
        });
        state.result = None;
        self.shared.wake.notify_one();
        state.generation
    }

    pub(crate) fn cancel(&mut self) -> u64 {
        let mut state = self.shared.state();
        state.generation += 1;
        state.cancel.cancel();
        state.next = None;
        state.result = None;
        state.generation
    }

    pub(crate) fn take(&mut self) -> ResultSlot<T> {
        self.shared.state().result.take()
    }
}

impl<Q, T> Drop for Worker<Q, T> {
    fn drop(&mut self) {
        {
            let mut state = self.shared.state();
            state.stopped = true;
            state.cancel.cancel();
            state.next = None;
        }
        self.shared.wake.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
