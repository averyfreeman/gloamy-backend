//! Per-thread Session Lane Scheduler.
//!
//! Guarantees that concurrent turns targeting the same `thread_id` never race
//! on conversation history or workspace mutations, while turns targeting
//! different threads proceed concurrently. Idle lanes are automatically
//! reclaimed via weak references.

use parking_lot::Mutex as SyncMutex;
use std::collections::HashMap;
use std::sync::{Arc, Weak};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

#[derive(Default)]
pub struct SessionLanes {
    lanes: SyncMutex<HashMap<String, Weak<AsyncMutex<()>>>>,
}

impl SessionLanes {
    pub fn new() -> Self {
        Self::default()
    }

    fn lane(&self, key: &str) -> Arc<AsyncMutex<()>> {
        let mut map = self.lanes.lock();
        if let Some(existing) = map.get(key).and_then(Weak::upgrade) {
            return existing;
        }
        if map.len() > 256 {
            map.retain(|_, weak| weak.strong_count() > 0);
        }
        let mutex = Arc::new(AsyncMutex::new(()));
        map.insert(key.to_owned(), Arc::downgrade(&mutex));
        mutex
    }

    /// Acquire exclusive execution rights for `key`, queuing behind any in-flight turn.
    pub async fn acquire(&self, key: &str) -> OwnedMutexGuard<()> {
        self.lane(key).lock_owned().await
    }

    /// Try to acquire exclusive execution rights for `key` without waiting.
    /// Returns `None` if another turn is already running on `key`.
    pub fn try_acquire(&self, key: &str) -> Option<OwnedMutexGuard<()>> {
        self.lane(key).try_lock_owned().ok()
    }

    /// Number of tracked lane entries (including any unpruned weak entries).
    #[cfg(test)]
    pub(crate) fn tracked_entries(&self) -> usize {
        self.lanes.lock().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[tokio::test]
    async fn serializes_concurrent_turns_on_same_thread() {
        let lanes = Arc::new(SessionLanes::new());
        let in_flight = Arc::new(AtomicUsize::new(0));
        let max_overlap = Arc::new(AtomicUsize::new(0));

        let mut handles = Vec::new();
        for _ in 0..4 {
            let lanes = Arc::clone(&lanes);
            let in_flight = Arc::clone(&in_flight);
            let max_overlap = Arc::clone(&max_overlap);
            handles.push(tokio::spawn(async move {
                let _guard = lanes.acquire("thread-1").await;
                let active = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                max_overlap.fetch_max(active, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(15)).await;
                in_flight.fetch_sub(1, Ordering::SeqCst);
            }));
        }
        for h in handles {
            h.await.unwrap();
        }
        assert_eq!(max_overlap.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn allows_parallel_turns_across_distinct_threads() {
        let lanes = Arc::new(SessionLanes::new());
        let g1 = lanes.try_acquire("thread-a");
        let g2 = lanes.try_acquire("thread-b");
        assert!(g1.is_some());
        assert!(g2.is_some());
        assert!(lanes.try_acquire("thread-a").is_none());
        drop(g1);
        assert!(lanes.try_acquire("thread-a").is_some());
    }

    #[tokio::test]
    async fn prunes_idle_lanes_above_threshold() {
        let lanes = SessionLanes::new();
        for i in 0..300 {
            let _guard = lanes.acquire(&format!("ephemeral-{i}")).await;
        }
        let _guard = lanes.acquire("final-thread").await;
        assert!(lanes.tracked_entries() < 50);
    }
}
