use std::time::{Duration, Instant};

const MAX: Duration = Duration::from_secs(100 * 3600 - 1);

#[derive(Clone, Copy, Debug, Default)]
pub struct Timer {
    started: Option<Instant>,
    saved: Duration,
    limit: Option<Duration>,
    active: bool,
}

impl Timer {
    pub fn start(&mut self, now: Instant, limit: Option<Duration>) {
        *self = Self {
            started: Some(now),
            saved: Duration::ZERO,
            limit: limit.map(|d| d.min(MAX)),
            active: true,
        };
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn running(&self) -> bool {
        self.started.is_some()
    }

    pub fn active(&self) -> bool {
        self.active
    }

    pub fn limit(&self) -> Option<Duration> {
        self.limit
    }

    // Timers wake the UI; elapsed time never depends on the number of ticks.
    fn elapsed(&self, now: Instant) -> Duration {
        let current = self
            .started
            .map_or(Duration::ZERO, |t| now.saturating_duration_since(t));
        (self.saved + current).min(self.limit.unwrap_or(MAX))
    }

    pub fn pause(&mut self, now: Instant) {
        self.saved = self.elapsed(now);
        self.started = None;
    }

    pub fn resume(&mut self, now: Instant) {
        if self.active {
            self.started.get_or_insert(now);
        }
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        if !self.active || self.elapsed(now) < self.limit.unwrap_or(MAX) {
            return false;
        }
        self.pause(now);
        self.active = false;
        true
    }

    pub fn progress(&self, now: Instant) -> Option<f32> {
        self.limit.map(|d| {
            if d.is_zero() {
                1.
            } else {
                self.elapsed(now).as_secs_f32() / d.as_secs_f32()
            }
        })
    }

    pub fn seconds(&self, now: Instant) -> u64 {
        let elapsed = self.elapsed(now);
        match self.limit {
            Some(limit) => {
                // Never display 00:00 while time remains.
                let left = limit - elapsed;
                left.as_secs() + u64::from(left.subsec_nanos() != 0)
            }
            None => elapsed.as_secs(),
        }
    }
    pub fn label(&self, now: Instant) -> String {
        label(self.seconds(now))
    }
}
pub fn label(secs: u64) -> String {
    let mins = secs / 60;
    if mins < 60 {
        format!("{mins:02}:{:02}", secs % 60)
    } else {
        format!("{}:{:02}:{:02}", mins / 60, mins % 60, secs % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delayed_ticks_pause_and_completion_are_monotonic() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut timer = Timer::default();
        timer.start(start, Some(Duration::from_secs(60)));
        assert_eq!(timer.label(at(1)), "01:00");
        timer.pause(at(15_500));
        assert!(timer.active() && !timer.running());
        assert!(!timer.tick(at(88_000)));
        assert_eq!(timer.label(at(88_000)), "00:45");
        timer.resume(at(90_000));
        timer.resume(at(90_500));
        assert_eq!(timer.progress(at(104_500)), Some(0.5));
        assert_eq!(timer.label(at(134_499)), "00:01");
        assert!(timer.tick(at(200_000)));
        timer.resume(at(202_000));
        assert!(!timer.tick(at(220_000)));
        assert!(!timer.active() && !timer.running());
        assert_eq!(timer.label(at(220_000)), "00:00");
        assert_eq!(timer.progress(at(220_000)), Some(1.));
        timer.reset();
        assert_eq!(timer.limit(), None);
    }

    #[test]
    fn stopwatch_and_zero_countdown_stay_in_bounds() {
        let start = Instant::now();
        let mut timer = Timer::default();
        timer.start(start, Some(Duration::ZERO));
        assert_eq!(timer.progress(start), Some(1.));
        assert!(timer.tick(start));
        timer.start(start, None);
        let hour = start + Duration::from_secs(3600);
        assert_eq!(timer.label(hour), "1:00:00");
        assert_eq!(timer.progress(hour), None);
        assert!(timer.tick(hour + MAX));
        assert_eq!(timer.label(hour + MAX), "99:59:59");
    }
}
