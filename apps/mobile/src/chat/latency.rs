//! Foreground latency sampling over the encrypted link.

use std::collections::VecDeque;
use std::time::Duration;
use tokio::time::Instant;

use crate::probe::app::MAX_LATENCY_MS;
use peno_chat_presentation::latency::LATENCY_STALE_MS;

pub(super) const PING_FIRST_DELAY: Duration = Duration::from_millis(500);
pub(super) const PING_INTERVAL: Duration = Duration::from_secs(5);
pub(super) const PING_TIMEOUT: Duration = Duration::from_secs(3);
pub(super) const SAMPLE_WINDOW: usize = 5;
const STALE: Duration = Duration::from_millis(LATENCY_STALE_MS as u64);
const IDLE_WAKE: Duration = Duration::from_secs(3600);

pub(super) enum ProbeAction {
    SendPing(u64),
    TimedOut,
    Clear,
}

pub(super) struct Probe {
    enabled: bool,
    next_id: u64,
    pending: Option<(u64, Instant)>,
    next_ping: Instant,
    samples: VecDeque<u32>,
    last_sample: Option<Instant>,
    reported: Option<u32>,
}

impl Probe {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            enabled: false,
            next_id: 0,
            pending: None,
            next_ping: now + PING_FIRST_DELAY,
            samples: VecDeque::with_capacity(SAMPLE_WINDOW),
            last_sample: None,
            reported: None,
        }
    }

    /// The host only advertises `latency` once its first view arrives.
    pub(super) fn enable(&mut self, now: Instant) {
        if !self.enabled {
            self.enabled = true;
            if self.pending.is_none() && self.next_ping > now {
                self.next_ping = now;
            }
        }
    }

    pub(super) fn next_wake(&self, now: Instant) -> Instant {
        if !self.enabled && self.pending.is_none() && self.last_sample.is_none() {
            return now + IDLE_WAKE;
        }
        let mut wake = self.next_ping;
        if let Some((_, started)) = self.pending {
            wake = wake.min(started + PING_TIMEOUT);
        }
        if let Some(last) = self.last_sample {
            wake = wake.min(last + STALE);
        }
        wake
    }

    pub(super) fn tick(&mut self, now: Instant) -> Vec<ProbeAction> {
        let mut actions = Vec::new();
        if let Some((_, started)) = self.pending
            && now.saturating_duration_since(started) >= PING_TIMEOUT
        {
            self.pending = None;
            actions.push(ProbeAction::TimedOut);
        }
        if let Some(last) = self.last_sample
            && now.saturating_duration_since(last) >= STALE
        {
            self.samples.clear();
            self.last_sample = None;
            self.reported = None;
            actions.push(ProbeAction::Clear);
        }
        if self.enabled && self.pending.is_none() && now >= self.next_ping {
            self.next_id = self.next_id.wrapping_add(1).max(1);
            self.pending = Some((self.next_id, now));
            self.next_ping = now + PING_INTERVAL;
            actions.push(ProbeAction::SendPing(self.next_id));
        }
        actions
    }

    /// Record a pong and return the new displayed median when it changed.
    pub(super) fn on_pong(&mut self, id: u64, now: Instant) -> Option<u32> {
        let (pending_id, started) = self.pending?;
        if pending_id != id {
            return None;
        }
        self.pending = None;
        let rtt = now
            .saturating_duration_since(started)
            .as_millis()
            .min(MAX_LATENCY_MS as u128) as u32;
        if self.samples.len() == SAMPLE_WINDOW {
            self.samples.pop_front();
        }
        self.samples.push_back(rtt);
        self.last_sample = Some(now);
        let median = median(&self.samples);
        if self.reported == Some(median) {
            None
        } else {
            self.reported = Some(median);
            Some(median)
        }
    }
}

fn median(samples: &VecDeque<u32>) -> u32 {
    let mut sorted: Vec<u32> = samples.iter().copied().collect();
    sorted.sort_unstable();
    let mid = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        ((sorted[mid - 1] as u64 + sorted[mid] as u64) / 2) as u32
    } else {
        sorted[mid]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_quiet_until_enabled_and_sends_one_ping_per_interval() {
        let base = Instant::now();
        let mut probe = Probe::new(base);
        assert!(probe.tick(base + PING_FIRST_DELAY).is_empty());
        probe.enable(base + Duration::from_millis(100));
        let actions = probe.tick(base + Duration::from_millis(100));
        assert!(matches!(actions.as_slice(), [ProbeAction::SendPing(1)]));
        assert_eq!(
            probe.on_pong(1, base + Duration::from_millis(150)),
            Some(50)
        );
        assert!(probe.tick(base + Duration::from_millis(200)).is_empty());
        let actions = probe.tick(base + PING_INTERVAL + Duration::from_millis(100));
        assert!(matches!(actions.as_slice(), [ProbeAction::SendPing(2)]));
    }

    #[test]
    fn pong_median_uses_recent_samples_and_reports_only_changes() {
        let base = Instant::now();
        let mut probe = Probe::new(base);
        probe.enable(base);
        let mut now = base;
        let mut last_report = None;
        let send = |probe: &mut Probe, now: Instant| -> u64 {
            let actions = probe.tick(now);
            let [ProbeAction::SendPing(id)] = actions.as_slice() else {
                panic!("expected ping");
            };
            *id
        };
        for (index, rtt) in [10u64, 30, 20, 80, 200, 300].into_iter().enumerate() {
            let id = send(&mut probe, now);
            let pong_at = now + Duration::from_millis(rtt);
            last_report = probe.on_pong(id, pong_at);
            if index == 0 {
                assert_eq!(last_report, Some(10));
            }
            now += PING_INTERVAL;
        }
        // Window keeps the last five samples (30, 20, 80, 200, 300) -> median 80.
        assert_eq!(last_report, Some(80));
        let first_id = send(&mut probe, now);
        assert_eq!(probe.on_pong(first_id + 7, now), None);
        assert_eq!(
            probe.on_pong(first_id, now + Duration::from_millis(80)),
            None
        );
    }

    #[test]
    fn timeouts_are_dropped_and_stale_samples_clear() {
        let base = Instant::now();
        let mut probe = Probe::new(base);
        probe.enable(base);
        let actions = probe.tick(base);
        let [ProbeAction::SendPing(id)] = actions.as_slice() else {
            panic!("expected ping");
        };
        let id = *id;
        let after_timeout = base + PING_TIMEOUT;
        let actions = probe.tick(after_timeout);
        assert!(matches!(actions.as_slice(), [ProbeAction::TimedOut]));
        assert_eq!(probe.on_pong(id, after_timeout), None);
        let next = after_timeout + PING_INTERVAL;
        let actions = probe.tick(next);
        let [ProbeAction::SendPing(next_id)] = actions.as_slice() else {
            panic!("expected next ping");
        };
        let next_id = *next_id;
        assert_eq!(
            probe.on_pong(next_id, next + Duration::from_millis(12)),
            Some(12)
        );
        let stale = next + Duration::from_millis(12) + STALE;
        let actions = probe.tick(stale);
        assert!(
            actions
                .iter()
                .any(|action| matches!(action, ProbeAction::Clear))
        );
    }

    #[test]
    fn disabled_or_timed_out_pings_never_spin() {
        let base = Instant::now();
        let mut probe = Probe::new(base);
        let idle = probe.next_wake(base);
        assert_eq!(idle, base + IDLE_WAKE);
        probe.enable(base);
        let _ = probe.tick(base);
        let wake = probe.next_wake(base + Duration::from_millis(10));
        assert_eq!(wake, base + PING_TIMEOUT);
    }
}
