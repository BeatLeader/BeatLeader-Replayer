//! One result computed off the UI thread: a job on blocking's pool, polled each frame without waiting. Dropping the
//! task cancels a job that hasn't started.

use std::panic::{catch_unwind, AssertUnwindSafe};

use futures_lite::future;

pub(crate) struct Task<T>(Option<blocking::Task<Option<T>>>);

impl<T: Send + 'static> Task<T> {
    pub(crate) fn spawn(job: impl FnOnce() -> T + Send + 'static) -> Task<T> {
        Task(Some(blocking::unblock(move || {
            catch_unwind(AssertUnwindSafe(job)).ok()
        })))
    }
}

impl<T> Task<T> {
    /// Once, when the job is done: its result, None when it panicked (the panic hook logged it).
    pub(crate) fn poll(&mut self) -> Option<Option<T>> {
        let done = future::block_on(future::poll_once(self.0.as_mut()?))?;
        self.0 = None;
        Some(done)
    }

    /// Blocks until the job is done: its result, None when it panicked or was already polled out.
    pub(crate) fn wait(mut self) -> Option<T> {
        future::block_on(self.0.take()?)
    }
}
