use std::time::{Duration, Instant};

pub const REST: [f32; 9] = [4.0, 8.0, 13.0, 18.0, 22.0, 14.0, 10.0, 7.0, 4.0];
pub const DOTS: [f32; 9] = [2.5; 9];
const PAUSE: Duration = Duration::from_millis(160);
const RESUME: Duration = Duration::from_millis(180);
const MIN_TICK: Duration = Duration::from_millis(27);

pub struct PlaybackBars {
    pub heights: [f32; 9],
    levels: [f32; 9],
    since: Option<Instant>,
    last_tick: Option<Instant>,
    transition: Option<(Instant, [f32; 9])>,
}

impl Default for PlaybackBars {
    fn default() -> Self {
        Self {
            heights: DOTS,
            levels: [0.0; 9],
            since: None,
            last_tick: None,
            transition: None,
        }
    }
}

impl PlaybackBars {
    pub fn suspend(&mut self) {
        self.since = None;
        self.last_tick = None;
        self.transition = None;
        self.levels = [0.0; 9];
    }

    /// Returns whether the visible indicator still needs animation frames.
    pub fn update(
        &mut self,
        now: Instant,
        playing: bool,
        peak: impl FnOnce() -> Option<f32>,
    ) -> bool {
        if playing != self.since.is_some() {
            self.transition = Some((now, self.heights));
            self.since = playing.then_some(now);
            self.last_tick = None;
        }
        let Some(since) = self.since else {
            let Some((start, from)) = self.transition else {
                self.heights = DOTS;
                return false;
            };
            let elapsed = now.saturating_duration_since(start);
            self.heights = blend(from, DOTS, elapsed, PAUSE);
            if elapsed >= PAUSE {
                self.transition = None;
            }
            return elapsed < PAUSE;
        };

        let elapsed = self
            .last_tick
            .map_or(MIN_TICK, |last| now.saturating_duration_since(last));
        if elapsed < MIN_TICK {
            return true;
        }
        self.last_tick = Some(now);
        let dt = elapsed.as_secs_f32().min(0.1);
        let t = now.saturating_duration_since(since).as_secs_f32();
        let crest = (t * 4.7).sin();
        let gain = peak().map_or(1.0, |level| level.clamp(0.0, 1.0).sqrt());
        let attack = 1.0 - (-dt / 0.035).exp();
        let release = 1.0 - (-dt / 0.095).exp();
        for (i, level) in self.levels.iter_mut().enumerate() {
            let x = i as f32;
            let fast = (t * (7.9 + x * 0.63) + x * 1.91 + crest * 0.82).sin();
            let slow = (t * (3.2 + x * 0.29) - x * 0.98).sin();
            let target = gain * (0.65 + 0.22 * fast + 0.13 * slow);
            *level += (target - *level) * if target > *level { attack } else { release };
            if gain == 0.0 && *level < 0.0005 {
                *level = 0.0;
            }
        }
        let moving = std::array::from_fn(|i| DOTS[i] + (REST[i] - DOTS[i]) * self.levels[i]);
        if let Some((start, from)) = self.transition {
            let elapsed = now.saturating_duration_since(start);
            self.heights = blend(from, moving, elapsed, RESUME);
            if elapsed >= RESUME {
                self.transition = None;
            }
        } else {
            self.heights = moving;
        }
        true
    }
}

fn blend(from: [f32; 9], to: [f32; 9], elapsed: Duration, duration: Duration) -> [f32; 9] {
    if elapsed >= duration {
        return to;
    }
    let t = (elapsed.as_secs_f32() / duration.as_secs_f32()).min(1.0);
    let smooth = t * t * (3.0 - 2.0 * t);
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * smooth)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_stay_in_bounds_pause_to_dots_and_only_poll_while_playing() {
        let start = Instant::now();
        let mut bars = PlaybackBars::default();
        assert!(bars.update(start, true, || None));
        assert_eq!(bars.heights, DOTS);
        assert!(
            bars.update(start + Duration::from_millis(10), true, || panic!(
                "too soon"
            ))
        );
        let mut poses = Vec::new();
        for tick in 1..=20 {
            assert!(bars.update(start + Duration::from_millis(33 * tick), true, || Some(0.7)));
            for (i, height) in bars.heights.into_iter().enumerate() {
                assert!((DOTS[i]..=REST[i]).contains(&height));
            }
            poses.push(bars.heights);
        }
        assert_ne!(poses[11], poses[13]);
        assert!(poses.iter().any(|h| h[4] > h[0] * 2.0 && h[4] > h[8] * 2.0));
        let last = bars.heights;
        let pause = start + Duration::from_millis(680);
        assert!(bars.update(pause, false, || panic!("paused")));
        assert_eq!(bars.heights, last);
        assert!(
            bars.update(pause + Duration::from_millis(80), false, || panic!(
                "paused"
            ))
        );
        assert_eq!(bars.heights, blend(last, DOTS, PAUSE / 2, PAUSE));
        assert!(!bars.update(pause + PAUSE, false, || panic!("paused")));
        assert_eq!(bars.heights, DOTS);
        assert!(!bars.update(pause + PAUSE * 2, false, || panic!("paused")));
    }

    #[test]
    fn sustained_silence_stops_identical_paints_and_resumes_on_signal() {
        let start = Instant::now();
        let mut bars = PlaybackBars::default();
        let mut changes = 0;
        for tick in 0..=180 {
            let previous = bars.heights;
            let active = bars.update(start + Duration::from_millis(33 * tick), true, || {
                Some(if tick < 30 { 0.7 } else { 0.0 })
            });
            assert!(active);
            if tick >= 60 && previous != bars.heights {
                changes += 1;
            }
        }
        assert_eq!(changes, 0);
        assert_eq!(bars.heights, DOTS);
        bars.update(start + Duration::from_secs(7), true, || Some(0.9));
        assert_ne!(bars.heights, DOTS);
    }

    #[test]
    fn real_silence_and_signal_produce_distinct_heights() {
        let start = Instant::now();
        let mut silent = PlaybackBars::default();
        let mut audible = PlaybackBars::default();
        for step in 0..=6 {
            let now = start + Duration::from_millis(step * 33);
            audible.update(now, true, || Some(0.5));
            silent.update(now, true, || Some(0.0));
        }
        assert_eq!(silent.heights, DOTS);
        assert!(audible.heights[4] > audible.heights[0]);
        assert!(audible.transition.is_none());
    }
}
