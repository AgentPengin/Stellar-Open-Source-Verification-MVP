use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use tokio::sync::Mutex;

use crate::{config::Config, store::VerificationStore};

#[derive(Debug, Clone)]
pub struct AppState {
    pub store: Arc<VerificationStore>,
    pub config: Config,
    pub write_rate_limiter: Arc<Mutex<WriteRateLimiter>>,
}

impl AppState {
    pub fn new(store: VerificationStore, config: Config) -> Self {
        Self {
            store: Arc::new(store),
            config,
            write_rate_limiter: Arc::new(Mutex::new(WriteRateLimiter::new())),
        }
    }
}

#[derive(Debug)]
pub struct WriteRateLimiter {
    window_started_at: Instant,
    used_in_window: u32,
}

impl WriteRateLimiter {
    fn new() -> Self {
        Self {
            window_started_at: Instant::now(),
            used_in_window: 0,
        }
    }

    pub fn try_acquire(&mut self, limit_per_minute: u32) -> bool {
        if limit_per_minute == 0 {
            return true;
        }

        if self.window_started_at.elapsed() >= Duration::from_secs(60) {
            self.window_started_at = Instant::now();
            self.used_in_window = 0;
        }

        if self.used_in_window >= limit_per_minute {
            return false;
        }

        self.used_in_window += 1;
        true
    }
}
