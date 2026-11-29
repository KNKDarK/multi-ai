use std::sync::atomic::{AtomicU64, Ordering};
#[derive(Default)]
pub struct Metrics {
    pub load_ms: AtomicU64,
    pub inference_ms: AtomicU64,
    pub ttft_ms: AtomicU64,
    pub tokens: AtomicU64,
    pub swaps: AtomicU64,
}
impl Metrics {
    pub fn reset(&self) {
        for x in [
            &self.load_ms,
            &self.inference_ms,
            &self.ttft_ms,
            &self.tokens,
            &self.swaps,
        ] {
            x.store(0, Ordering::Relaxed);
        }
    }
}
