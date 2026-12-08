use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc,
};

#[derive(Default)]
pub struct Slot {
    busy: AtomicBool,
    generation: Arc<AtomicU64>,
    request_id: AtomicU64,
}
#[derive(Default)]
pub struct AccountJobs {
    pub ytm: Arc<Slot>,
    pub spotify: Arc<Slot>,
    pub recommendations: Arc<Slot>,
    pub selfhost: Arc<Slot>,
}
pub struct Session {
    slot: Arc<Slot>,
    generation: u64,
}
impl Slot {
    pub fn begin(self: &Arc<Self>) -> Result<Session, String> {
        self.busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .map_err(|_| "该账号已有操作进行中，请先取消或稍后重试".to_string())?;
        // Every admission gets a distinct generation, including same-ID retries.
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        Ok(Session {
            slot: self.clone(),
            generation,
        })
    }
    pub(crate) fn begin_request(self: &Arc<Self>, request_id: u64) -> Result<Session, String> {
        if request_id == 0 {
            return Err("Invalid account request ID".into());
        }
        let session = self.begin()?;
        self.request_id.store(request_id, Ordering::SeqCst);
        Ok(session)
    }
    pub(crate) fn cancel_request(&self, request_id: u64) {
        // Read generation first. Drop clears request_id before releasing busy;
        // any newer admission changes generation before publishing its ID.
        let expected = self.generation.load(Ordering::SeqCst);
        if request_id != 0 && self.request_id.load(Ordering::SeqCst) == request_id {
            let _ = self.generation.compare_exchange(
                expected,
                expected.wrapping_add(1),
                Ordering::SeqCst,
                Ordering::SeqCst,
            );
        }
    }
    pub fn cancel(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
    }
}
impl Session {
    /// Shared with cancellable backend HTTP requests; never sent over IPC.
    pub(crate) fn generation(&self) -> (Arc<AtomicU64>, u64) {
        (Arc::clone(&self.slot.generation), self.generation)
    }

    pub fn check(&self) -> Result<(), String> {
        if self.generation == self.slot.generation.load(Ordering::SeqCst) {
            Ok(())
        } else {
            Err("操作已取消".into())
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.slot.request_id.store(0, Ordering::SeqCst);
        self.slot.busy.store(false, Ordering::SeqCst);
    }
}
