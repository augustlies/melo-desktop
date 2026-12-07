use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc,
};

#[derive(Default)]
pub struct Slot {
    busy: AtomicBool,
    generation: AtomicU64,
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
        let generation = self.generation.load(Ordering::SeqCst);
        Ok(Session {
            slot: self.clone(),
            generation,
        })
    }
    pub fn cancel(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
    }
}
impl Session {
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
        self.slot.busy.store(false, Ordering::SeqCst);
    }
}
