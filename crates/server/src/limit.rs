//! Small in-memory fixed-window rate limits (one server process, so no shared store needed).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct Window {
    max: u32,
    every: Duration,
    hits: Mutex<HashMap<String, (Instant, u32)>>,
}

impl Window {
    pub fn new(max: u32, every: Duration) -> Self {
        Self { max, every, hits: Mutex::new(HashMap::new()) }
    }

    pub fn allow(&self, key: &str) -> bool {
        let now = Instant::now();
        let mut hits = self.hits.lock().expect("limiter lock");
        if hits.len() > 100_000 {
            hits.retain(|_, (start, _)| now.duration_since(*start) < self.every);
        }
        let e = hits.entry(key.to_string()).or_insert((now, 0));
        if now.duration_since(e.0) >= self.every {
            *e = (now, 0);
        }
        e.1 += 1;
        e.1 <= self.max
    }
}

pub struct Limits {
    pub register: Window,
    pub uploads: Window,
    pub public: Window,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            register: Window::new(10, Duration::from_secs(3600)),
            uploads: Window::new(300, Duration::from_secs(86_400)),
            public: Window::new(120, Duration::from_secs(60)),
        }
    }
}
