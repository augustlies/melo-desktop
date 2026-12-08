//! One active blocking decode and one replaceable pending job per lane.
//! Foreground and local speculation have independent lanes. Cancellation still
//! belongs to the initiating generation; shutdown never waits on network/OS I/O.
use std::sync::{Arc, Condvar, Mutex};

type Job = Box<dyn FnOnce() + Send + 'static>;

#[derive(Default)]
struct State {
    pending: Option<Job>,
    closed: bool,
}

pub(super) struct LoadingWorker {
    state: Arc<(Mutex<State>, Condvar)>,
}

impl LoadingWorker {
    pub(super) fn new(name: &str) -> Self {
        let state = Arc::new((Mutex::new(State::default()), Condvar::new()));
        let worker = state.clone();
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || loop {
                let job = {
                    let (lock, ready) = &*worker;
                    let mut state = lock.lock().expect("loading slot");
                    while !state.closed && state.pending.is_none() {
                        state = ready.wait(state).expect("loading slot");
                    }
                    if state.closed {
                        return;
                    }
                    state.pending.take().unwrap()
                };
                job();
            })
            .expect("spawn audio loading worker");
        Self { state }
    }

    pub(super) fn submit(&self, job: impl FnOnce() + Send + 'static) {
        let replaced = {
            let (lock, ready) = &*self.state;
            let mut state = lock.lock().expect("loading slot");
            let replaced = state.pending.replace(Box::new(job));
            ready.notify_one();
            replaced
        };
        // Captures can own files/PCM. Drop outside the slot lock.
        drop(replaced);
    }

    pub(super) fn clear(&self) {
        let pending = self.state.0.lock().expect("loading slot").pending.take();
        drop(pending);
    }
}

impl Drop for LoadingWorker {
    fn drop(&mut self) {
        let pending = {
            let (lock, ready) = &*self.state;
            let mut state = lock.lock().expect("loading slot");
            state.closed = true;
            let pending = state.pending.take();
            ready.notify_one();
            pending
        };
        drop(pending);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    #[test]
    fn replacement_clear_and_shutdown_release_pending_captures() {
        let worker = LoadingWorker::new("melo-loading-test");
        let owner = Arc::new(());
        let weak_state = Arc::downgrade(&worker.state);
        let (started, start) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        worker.submit(move || {
            started.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(3)).unwrap();
        });
        start.recv_timeout(Duration::from_secs(3)).unwrap();
        let (executed, unexpected) = mpsc::channel();
        for _ in 0..256 {
            let capture = owner.clone();
            let executed = executed.clone();
            worker.submit(move || {
                drop(capture);
                executed.send(()).unwrap();
            });
            assert_eq!(Arc::strong_count(&owner), 2);
        }
        worker.clear();
        assert_eq!(Arc::strong_count(&owner), 1);
        let capture = owner.clone();
        worker.submit(move || {
            drop(capture);
            executed.send(()).unwrap();
        });
        // Must return while the active job remains blocked.
        drop(worker);
        assert_eq!(Arc::strong_count(&owner), 1);
        release.send(()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while weak_state.upgrade().is_some() {
            assert!(
                std::time::Instant::now() < deadline,
                "worker survived shutdown"
            );
            std::thread::yield_now();
        }
        assert!(unexpected.try_iter().next().is_none());
    }
}
