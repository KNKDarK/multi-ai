use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

#[derive(Clone)]
pub struct Scheduler {
    pub slot: Arc<Semaphore>,
    pub queued: Arc<AtomicUsize>,
    capacity: usize,
    auto_drain: bool,
}
impl Scheduler {
    pub fn new(capacity: usize, auto_drain: bool) -> Self {
        Self {
            slot: Arc::new(Semaphore::new(1)),
            queued: Arc::new(AtomicUsize::new(0)),
            capacity,
            auto_drain,
        }
    }
    pub async fn acquire(&self) -> Result<(OwnedSemaphorePermit, bool), String> {
        let was_queued = self.slot.available_permits() == 0;
        if was_queued {
            let n = self.queued.fetch_add(1, Ordering::AcqRel);
            if n >= self.capacity {
                self.queued.fetch_sub(1, Ordering::AcqRel);
                return Err("queue full".into());
            }
        }
        let p = self
            .slot
            .clone()
            .acquire_owned()
            .await
            .map_err(|e| e.to_string())?;
        if was_queued {
            self.queued.fetch_sub(1, Ordering::AcqRel);
        }
        let _drain_policy = self.auto_drain;
        Ok((p, !was_queued))
    }
    pub fn pending(&self) -> usize {
        self.queued.load(Ordering::Relaxed)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn queued_and_backpressure() {
        let s = Scheduler::new(1, true);
        let first = s.slot.clone().acquire_owned().await.unwrap();
        let s2 = s.clone();
        let waiter = tokio::spawn(async move { s2.acquire().await });
        tokio::task::yield_now().await;
        assert_eq!(s.pending(), 1);
        assert!(s.acquire().await.is_err());
        drop(first);
        let (p, _) = waiter.await.unwrap().unwrap();
        drop(p);
        assert_eq!(s.pending(), 0)
    }
    #[tokio::test]
    async fn single_slot() {
        let s = Scheduler::new(4, false);
        let p = s.slot.clone().acquire_owned().await.unwrap();
        assert_eq!(s.slot.available_permits(), 0);
        drop(p);
        assert_eq!(s.slot.available_permits(), 1)
    }
}
