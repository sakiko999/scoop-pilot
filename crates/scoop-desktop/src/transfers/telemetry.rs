//! Time and byte calculations for a single transport attempt.
use crate::catalog::bytes;
use scoop_engine::{DownloadState, Progress, SpeedPoint};

pub(super) const WINDOW_MS: u64 = 60_000;
// A stalled downloader doesn't report zero. Let its reading expire and
// leave a break in the graph until the next actual measurement arrives.
const GAP_MS: u64 = 3_000;

pub(super) fn duration(ms: u64) -> String {
    let seconds = ms / 1_000;
    let mm_ss = format!("{:02}:{:02}", seconds / 60 % 60, seconds % 60);
    if seconds < 3_600 {
        mm_ss
    } else {
        format!("{}:{mm_ss}", seconds / 3_600)
    }
}

pub(super) fn rate(speed: Option<u64>) -> String {
    speed.map_or_else(|| "—".into(), |value| format!("{}/s", bytes(value)))
}

pub(super) fn progress_text(progress: Option<&Progress>, unknown: &str) -> String {
    let Some(p) = progress else {
        return "—".into();
    };
    let done = bytes(p.downloaded);
    match p.total {
        Some(total) if total > 0 => format!("{done} / {}", bytes(total)),
        _ if !unknown.is_empty() => format!("{done} · {unknown}"),
        _ => done,
    }
}

/// The label and the bar are derived from the same reading. Reserve 100%
/// for the last byte, even if rounding to a tenth would show it earlier.
pub(super) fn fraction(progress: Option<&Progress>) -> Option<(f32, String)> {
    let p = progress?;
    let total = p.total.filter(|n| *n > 0)?;
    if p.downloaded >= total {
        return Some((1., "100%".into()));
    }
    let tenths =
        ((u128::from(p.downloaded) * 1_000 + u128::from(total / 2)) / u128::from(total)).min(999);
    Some((
        (p.downloaded as f32 / total as f32).min(1. - f32::EPSILON),
        format!("{}.{}%", tenths / 10, tenths % 10),
    ))
}

pub(super) struct Readings {
    pub active: bool,
    pub elapsed: u64,
    pub speed: Option<u64>,
    pub average: Option<u64>,
    pub connections: Option<u64>,
    pub remaining: Option<u64>,
}

impl Readings {
    pub fn new(
        state: DownloadState,
        elapsed: u64,
        since_start: u64,
        progress: Option<&Progress>,
        latest: Option<&SpeedPoint>,
    ) -> Self {
        let active = state == DownloadState::Downloading;
        // Checksum verification and installation are not transfer time.
        let now = if active {
            elapsed.max(since_start)
        } else {
            elapsed
        };
        let fresh = active && now - elapsed <= GAP_MS;
        let speed = progress.filter(|_| fresh).and_then(|p| p.speed);
        let average = progress.filter(|_| now != 0).map(|p| {
            (u128::from(p.downloaded) * 1_000 / u128::from(now)).min(u128::from(u64::MAX)) as u64
        });
        let remaining = progress.and_then(|p| {
            let left = p.total?.checked_sub(p.downloaded)?;
            let speed = speed.filter(|s| *s != 0)?;
            (left > 0).then(|| left.div_ceil(speed).saturating_mul(1_000))
        });
        let connections = if active {
            progress.filter(|_| fresh).and_then(|p| p.connections)
        } else {
            latest.and_then(|s| s.connections)
        };
        Self {
            active,
            elapsed: now,
            speed,
            average,
            connections,
            remaining,
        }
    }
}

/// Position readings in elapsed time, not by sample index. The downloader
/// may report at irregular intervals, pause, or complete between readings.
pub(super) struct Series {
    pub points: Vec<SpeedPoint>,
    pub top: f64,
    start: u64,
    span: u64,
}

impl Series {
    pub fn new(mut points: Vec<SpeedPoint>, elapsed: u64) -> Self {
        let end = elapsed.max(points.last().map_or(0, |p| p.elapsed)).max(1);
        let start = end.saturating_sub(WINDOW_MS);
        points.retain(|p| p.elapsed >= start);
        let peak = points.iter().map(|s| s.speed).max().unwrap_or(0).max(4) as f64;
        let unit = 1024_f64.powi(peak.log(1024.).floor() as i32);
        let step = 10_f64.powi((peak / unit).log10().floor() as i32) * unit;
        let top = [1., 1.25, 1.5, 2., 2.5, 3., 4., 5., 6., 8., 10.]
            .into_iter()
            .map(|n| n * step)
            .find(|value| *value >= peak)
            .unwrap_or(peak);
        Self {
            points,
            top,
            start,
            span: end - start,
        }
    }

    pub fn segments(&self) -> impl Iterator<Item = &[SpeedPoint]> {
        self.points
            .chunk_by(|a, b| b.elapsed.saturating_sub(a.elapsed) <= GAP_MS)
    }

    pub fn x(&self, p: &SpeedPoint) -> f32 {
        (p.elapsed.saturating_sub(self.start) as f32 / self.span as f32).min(1.)
    }

    pub fn y(&self, p: &SpeedPoint) -> f32 {
        (1. - p.speed as f64 / self.top) as f32
    }

    pub fn nearest(&self, x: f32) -> Option<usize> {
        self.points
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| (self.x(a) - x).abs().total_cmp(&(self.x(b) - x).abs()))
            .map(|(ix, _)| ix)
    }

    pub fn tick(&self, index: u64, count: u64) -> String {
        self.time(self.start + self.span * index / count)
    }

    pub fn time(&self, ms: u64) -> String {
        match self.span {
            0..1_000 => format!("{:.3} s", ms as f64 / 1_000.),
            1_000..10_000 => format!("{:.2} s", ms as f64 / 1_000.),
            _ => duration(ms),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use DownloadState::{Downloading, Failed, Verified, Verifying};

    fn point(elapsed: u64, speed: u64) -> SpeedPoint {
        SpeedPoint {
            elapsed,
            speed,
            downloaded: 512,
            connections: Some(3),
        }
    }

    #[test]
    fn bar_and_label_finish_together() {
        let pos = |downloaded, total| {
            fraction(Some(&Progress {
                downloaded,
                total,
                ..Default::default()
            }))
        };
        assert_eq!(fraction(None), None);
        assert_eq!(pos(1024, None), None);
        assert_eq!(pos(0, Some(0)), None);
        assert_eq!(pos(0, Some(100)), Some((0., "0.0%".into())));
        assert_eq!(pos(11, Some(16)), Some((0.6875, "68.8%".into())));
        assert_eq!(pos(9_999, Some(10_000)).unwrap().1, "99.9%");
        let (fraction, label) = pos(u64::MAX - 1, Some(u64::MAX)).unwrap();
        assert!(fraction < 1.);
        assert_eq!(label, "99.9%");
        assert_eq!(pos(100, Some(100)), Some((1., "100%".into())));
        assert_eq!(pos(101, Some(100)), Some((1., "100%".into())));
    }

    #[test]
    fn unknown_zero_and_stale_rates_are_distinct() {
        assert_eq!(rate(None), "—");
        assert_eq!(rate(Some(0)), "0 B/s");
        assert_eq!(rate(Some(1_048_576)), "1 MB/s");
        assert_eq!(duration(59_000), "00:59");
        assert_eq!(duration(3_605_000), "1:00:05");
        let mut p = Progress {
            downloaded: 100,
            total: Some(1_000),
            speed: Some(400),
            connections: Some(2),
        };
        let read = |p: &Progress, now| Readings::new(Downloading, 2_000, now, Some(p), None);
        assert_eq!(read(&p, 2_000).remaining, Some(3_000));
        assert_eq!(read(&p, 2_000).average, Some(50));
        assert_eq!(read(&p, 5_000).connections, Some(2));
        let stale = read(&p, 5_001);
        assert_eq!(
            (stale.remaining, stale.speed, stale.connections),
            (None, None, None)
        );
        p.speed = Some(0);
        assert_eq!(read(&p, 2_000).remaining, None);
        assert_eq!(read(&p, 2_000).speed, Some(0));
        p.speed = None;
        assert_eq!(read(&p, 2_000).speed, None);
        p.speed = Some(200);
        for total in [None, Some(0), Some(99), Some(100)] {
            p.total = total;
            assert_eq!(read(&p, 2_000).remaining, None);
        }
    }

    #[test]
    fn completed_or_verifying_downloads_stop_the_clock_without_adding_a_zero_sample() {
        let p = Progress {
            downloaded: 2_000,
            total: Some(2_000),
            ..Default::default()
        };
        for state in [Failed, Verifying, Verified] {
            let reading = Readings::new(state, 2_000, 5_000, Some(&p), Some(&point(1_700, 1_200)));
            assert!(!reading.active);
            assert_eq!(reading.elapsed, 2_000);
            assert_eq!(reading.average, Some(1_000));
            assert_eq!(reading.connections, Some(3));
            assert_eq!(reading.speed, None);
            assert_eq!(reading.remaining, None);
        }
        assert_eq!(Readings::new(Verified, 0, 0, Some(&p), None).average, None);
    }

    #[test]
    fn graph_clips_to_last_minute_and_leaves_gaps_between_reports() {
        let graph = Series::new(
            vec![
                point(999, 999_999),
                point(1_000, 0),
                point(2_000, 1_024),
                point(59_000, 256),
                point(61_000, 512),
            ],
            61_000,
        );
        assert_eq!(graph.start, 1_000);
        assert_eq!(graph.span, 60_000);
        assert_eq!(graph.top, 1_024.);
        assert_eq!(graph.x(&graph.points[0]), 0.);
        assert_eq!(graph.y(&graph.points[0]), 1.);
        assert_eq!(graph.y(&graph.points[1]), 0.);
        assert_eq!(graph.y(&graph.points[2]), 0.75);
        assert_eq!(
            graph.segments().map(|s| s.len()).collect::<Vec<_>>(),
            [2, 2]
        );
        assert_eq!(graph.nearest(0.1), Some(1));
        assert_eq!(graph.nearest(0.93), Some(2));
        assert_eq!(graph.nearest(1.), Some(3));
        assert_eq!(graph.tick(4, 4), "01:01");
    }

    #[test]
    fn empty_or_single_readings_do_not_invent_speed_points() {
        let empty = Series::new(vec![point(0, 15)], 61_000);
        assert_eq!(empty.segments().count(), 0);
        assert_eq!(empty.nearest(0.), None);
        let graph = Series::new(vec![point(0, 0)], 0);
        assert_eq!(graph.points.len(), 1);
        assert_eq!(graph.tick(4, 4), "0.001 s");
        assert!(graph.top > 0.);
        assert_eq!(
            (graph.x(&graph.points[0]), graph.y(&graph.points[0])),
            (0., 1.)
        );
        assert_eq!(graph.nearest(0.9), Some(0));
    }
}
