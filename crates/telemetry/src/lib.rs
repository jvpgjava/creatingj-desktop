use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct LatencyTracker {
    capacity: usize,
    samples_us: VecDeque<u64>,
}

impl LatencyTracker {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(8);
        Self {
            capacity: cap,
            samples_us: VecDeque::with_capacity(cap),
        }
    }

    pub fn record(&mut self, duration: Duration) {
        if self.samples_us.len() == self.capacity {
            self.samples_us.pop_front();
        }
        let us = u64::try_from(duration.as_micros()).unwrap_or(u64::MAX);
        self.samples_us.push_back(us);
    }

    pub fn len(&self) -> usize {
        self.samples_us.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples_us.is_empty()
    }

    pub fn last_ms(&self) -> f64 {
        self.samples_us
            .back()
            .map_or(0.0, |us| (*us as f64) / 1000.0)
    }

    pub fn percentile_us(&self, percentile: f64) -> u64 {
        if self.samples_us.is_empty() {
            return 0;
        }
        let mut sorted: Vec<u64> = self.samples_us.iter().copied().collect();
        sorted.sort_unstable();
        let clamped = percentile.clamp(0.0, 100.0);
        let idx = ((clamped / 100.0) * (sorted.len().saturating_sub(1) as f64)).round() as usize;
        sorted[idx.min(sorted.len() - 1)]
    }

    pub fn snapshot(&self) -> LatencySnapshot {
        LatencySnapshot {
            samples: self.samples_us.len(),
            p50_us: self.percentile_us(50.0),
            p95_us: self.percentile_us(95.0),
            max_us: self.samples_us.iter().copied().max().unwrap_or(0),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LatencySnapshot {
    pub samples: usize,
    pub p50_us: u64,
    pub p95_us: u64,
    pub max_us: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaselineReport {
    pub app_name: String,
    pub version: String,
    pub os: String,
    pub arch: String,
    pub ui_engine: String,
    pub cold_init_us: u64,
    pub mascot_decode_us: u64,
    pub buffer_100k_viewport_us: u64,
    pub buffer_1k_inserts_us: u64,
    pub syntax_1k_lines_us: u64,
    pub rss_kib: Option<u64>,
    pub frame_budget_target_ms: u32,
    pub idle_repaint_mode: String,
}

pub fn measure_current_process_rss_kib() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                return rest.split_whitespace().next()?.parse::<u64>().ok();
            }
        }
        None
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let pid = std::process::id();
        let output = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .creation_flags(0x0800_0000)
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&output.stdout);
        let line = text.lines().next()?;
        let mem_col = line.rsplit(',').next()?.trim().trim_matches('"');
        let digits: String = mem_col.chars().filter(char::is_ascii_digit).collect();
        digits.parse::<u64>().ok()
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_p50_p95_and_respects_ring_capacity() {
        let mut tracker = LatencyTracker::new(10);
        for us in 1..=20 {
            tracker.record(Duration::from_micros(us * 100));
        }
        assert_eq!(tracker.len(), 10);
        let snap = tracker.snapshot();
        assert_eq!(snap.samples, 10);
        assert!(snap.p50_us >= 1500 && snap.p50_us <= 1600);
        assert!(snap.p95_us >= 1900 && snap.p95_us <= 2000);
        assert_eq!(snap.max_us, 2000);
    }

    #[test]
    fn measures_process_rss_without_panicking() {
        let rss = measure_current_process_rss_kib();
        if let Some(kib) = rss {
            assert!(kib > 0);
        }
    }
}
