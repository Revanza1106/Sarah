use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore};

use crate::error::AppError;

pub struct Admission {
    llm_slots: Arc<Semaphore>,
    per_user: Arc<Mutex<HashMap<String, usize>>>,
    waiting: Arc<AtomicUsize>,
    max_per_user: usize,
    max_queue_depth: usize,
    total_slots: usize,
}

impl Admission {
    pub fn new(max_concurrent_llm: usize, max_per_user: usize, max_queue_depth: usize) -> Self {
        Self {
            llm_slots: Arc::new(Semaphore::new(max_concurrent_llm)),
            per_user: Arc::new(Mutex::new(HashMap::new())),
            waiting: Arc::new(AtomicUsize::new(0)),
            max_per_user,
            max_queue_depth,
            total_slots: max_concurrent_llm,
        }
    }

    pub async fn begin_stream(&self, user_id: &str) -> Result<StreamGuard, AppError> {
        let mut map = self.per_user.lock().await;
        let count = map.entry(user_id.to_string()).or_insert(0);
        if *count >= self.max_per_user {
            return Err(AppError::TooManyStreams);
        }
        *count += 1;
        Ok(StreamGuard {
            per_user: self.per_user.clone(),
            user_id: user_id.to_string(),
        })
    }

    pub fn queue_position(&self) -> usize {
        let waiting = self.waiting.load(Ordering::Relaxed);
        let free = self.llm_slots.available_permits();
        waiting.saturating_sub(free)
    }

    pub fn waiting(&self) -> usize {
        self.waiting.load(Ordering::Relaxed)
    }

    pub fn free_slots(&self) -> usize {
        self.llm_slots.available_permits()
    }

    pub fn total_slots(&self) -> usize {
        self.total_slots
    }

    pub async fn acquire_llm(&self) -> Result<LlmPermit, AppError> {
        if self.waiting.load(Ordering::Relaxed) >= self.max_queue_depth {
            return Err(AppError::QueueFull);
        }
        self.waiting.fetch_add(1, Ordering::Relaxed);
        let permit = self
            .llm_slots
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| AppError::Internal("semaphore tertutup".into()));
        self.waiting.fetch_sub(1, Ordering::Relaxed);
        Ok(LlmPermit { _permit: permit? })
    }
}

pub struct LlmPermit {
    _permit: OwnedSemaphorePermit,
}

pub struct StreamGuard {
    per_user: Arc<Mutex<HashMap<String, usize>>>,
    user_id: String,
}

impl Drop for StreamGuard {
    fn drop(&mut self) {
        let per_user = self.per_user.clone();
        let user_id = self.user_id.clone();
        tokio::spawn(async move {
            let mut map = per_user.lock().await;
            if let Some(count) = map.get_mut(&user_id) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    map.remove(&user_id);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn menolak_stream_melebihi_batas_per_pengguna() {
        let a = Admission::new(2, 2, 32);
        let _g1 = a.begin_stream("u1").await.unwrap();
        let _g2 = a.begin_stream("u1").await.unwrap();
        assert!(a.begin_stream("u1").await.is_err());
        // Pengguna lain tidak terpengaruh.
        assert!(a.begin_stream("u2").await.is_ok());
    }

    #[tokio::test]
    async fn slot_llm_dibatasi() {
        let a = Admission::new(2, 5, 32);
        let p1 = a.acquire_llm().await.unwrap();
        let _p2 = a.acquire_llm().await.unwrap();
        assert_eq!(a.free_slots(), 0);
        drop(p1);
        assert_eq!(a.free_slots(), 1);
    }
}
