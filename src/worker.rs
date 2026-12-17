use std::{
    io,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread::{self, JoinHandle},
};

use crate::{domain::Scope, error::Error, git::process::Cancellation};

struct Request {
    generation: u64,
    scope: Scope,
    cancellation: Cancellation,
}

type ResultSlot<T> = Option<(u64, Result<T, Error>)>;

struct State<T> {
    generation: u64,
    cancel: Cancellation,
    next: Option<Request>,
    result: ResultSlot<T>,
    stopped: bool,
}

struct Shared<T> {
    state: Mutex<State<T>>,
    wake: Condvar,
}

impl<T> Shared<T> {
    fn state(&self) -> MutexGuard<'_, State<T>> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

pub(crate) struct Worker<T> {
    shared: Arc<Shared<T>>,
    thread: Option<JoinHandle<()>>,
}

impl<T: Send + 'static> Worker<T> {
    pub(crate) fn new(
        load: impl Fn(Scope, &Cancellation) -> Result<T, Error> + Send + 'static,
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
                    let result = load(request.scope, &request.cancellation);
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

    pub(crate) fn request(&mut self, scope: Scope) -> u64 {
        let mut state = self.shared.state();
        state.cancel.cancel();
        state.generation += 1;
        state.cancel = Cancellation::default();
        state.next = Some(Request {
            generation: state.generation,
            scope,
            cancellation: state.cancel.clone(),
        });
        state.result = None;
        self.shared.wake.notify_one();
        state.generation
    }

    pub(crate) fn take(&mut self) -> ResultSlot<T> {
        self.shared.state().result.take()
    }
}

impl<T> Drop for Worker<T> {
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
