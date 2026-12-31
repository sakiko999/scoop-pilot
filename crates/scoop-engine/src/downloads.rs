//! Session-only telemetry for one file and one transport attempt at a time.
//! Task notifications carry summaries. Only the selected chart reads samples.
use crate::{Progress, now};
use serde::Serialize;
use std::{collections::VecDeque, sync::Arc, time::Instant};

const WINDOW_MS: u64 = 60_000;
const INTERVAL_MS: u64 = 250;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DownloadState {
    Downloading,
    Verifying,
    Verified,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, Serialize)]
pub struct SpeedPoint {
    /// Milliseconds since the transfer started, using a monotonic clock.
    pub elapsed: u64,
    pub speed: u64,
    pub downloaded: u64,
    pub connections: Option<u64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    pub id: u64,
    pub file: String,
    pub transport: &'static str,
    pub via_proxy: bool,
    pub state: DownloadState,
    pub started: u64,
    /// Transfer time excludes checksum verification and package installation.
    pub elapsed: u64,
    pub progress: Option<Progress>,
    pub peak: Option<u64>,
    #[serde(skip)]
    start: Instant,
    #[serde(skip)]
    samples: Arc<VecDeque<SpeedPoint>>,
}

impl Download {
    pub(crate) fn new(id: u64, file: String, transport: &'static str, via_proxy: bool) -> Self {
        Self {
            id,
            file,
            transport,
            via_proxy,
            state: DownloadState::Downloading,
            started: now(),
            elapsed: 0,
            progress: None,
            peak: None,
            start: Instant::now(),
            samples: Arc::default(),
        }
    }

    pub(crate) fn samples(&self) -> Vec<SpeedPoint> {
        self.samples.iter().cloned().collect()
    }

    pub(crate) fn record(&mut self, progress: Progress) {
        self.record_at(progress, self.start.elapsed().as_millis() as u64);
    }

    fn record_at(&mut self, progress: Progress, elapsed: u64) {
        self.elapsed = elapsed;
        let samples = Arc::make_mut(&mut self.samples);
        let cutoff = elapsed.saturating_sub(WINDOW_MS);
        while samples.front().is_some_and(|p| p.elapsed < cutoff) {
            samples.pop_front();
        }
        // Zero is a real reading. Completion and byte-only reports omit speed.
        if let Some(speed) = progress.speed {
            self.peak = Some(self.peak.unwrap_or_default().max(speed));
            if samples
                .back()
                .is_some_and(|p| p.elapsed / INTERVAL_MS == elapsed / INTERVAL_MS)
            {
                samples.pop_back();
            }
            samples.push_back(SpeedPoint {
                elapsed,
                speed,
                downloaded: progress.downloaded,
                connections: progress.connections,
            });
        }
        self.progress = Some(progress);
    }

    pub(crate) fn verifying(&mut self, size: Option<u64>) {
        if let Some(size) = size {
            self.record(Progress {
                downloaded: size,
                total: Some(size),
                ..Progress::default()
            });
        }
        self.transition(DownloadState::Verifying);
    }

    pub(crate) fn transition(&mut self, state: DownloadState) {
        if self.state == DownloadState::Downloading {
            self.elapsed = self.start.elapsed().as_millis() as u64;
        } else if self.state != DownloadState::Verifying {
            // Cancelling an installation cannot undo a verified transfer.
            return;
        }
        self.state = state;
        if let Some(progress) = &mut self.progress {
            progress.speed = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_are_bounded_private_and_preserve_true_peak_and_zero() {
        let mut d = Download::new(1, "test.zip".into(), "curl", false);
        d.record_at(
            Progress {
                speed: Some(900),
                ..Default::default()
            },
            0,
        );
        let snapshot = d.clone();
        for elapsed in (10..=120_000).step_by(10) {
            d.record_at(
                Progress {
                    speed: Some(42),
                    ..Default::default()
                },
                elapsed,
            );
        }
        d.record_at(
            Progress {
                speed: Some(0),
                ..Default::default()
            },
            120_001,
        );
        assert_eq!(d.peak, Some(900));
        assert!(d.samples.len() <= 241);
        assert!(d.samples.front().unwrap().elapsed >= 60_001);
        assert_eq!(d.samples.back().unwrap().speed, 0);
        assert_eq!(snapshot.samples().len(), 1);
        let summary = serde_json::to_value(&d).unwrap();
        assert!(summary.get("samples").is_none());
        assert!(summary.get("start").is_none());
    }

    #[test]
    fn completion_does_not_invent_speed_or_extend_transfer_time() {
        let mut d = Download::new(1, "test.zip".into(), "MDM CLI", true);
        d.record(Progress {
            downloaded: 500,
            ..Progress::default()
        });
        d.verifying(Some(1000));
        assert_eq!(d.state, DownloadState::Verifying);
        let duration = d.elapsed;
        d.transition(DownloadState::Verified);
        d.transition(DownloadState::Cancelled);
        assert_eq!(d.state, DownloadState::Verified);
        assert_eq!(d.elapsed, duration);
        assert!(d.samples().is_empty());
        assert_eq!(d.peak, None);
        assert_eq!(d.progress.unwrap().total, Some(1000));
    }
}
