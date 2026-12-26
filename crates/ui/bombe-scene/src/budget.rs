//! The frame budget: how often a running scene is drawn, and when its light effects are dropped.
//!
//! Plain arithmetic with no browser in it. The app's own tests compile this file too
//! (`crates/ui/src/bombe_bg/scene_file.rs`), so it runs in every test run.

/// How many drawn frames one judgement of the budget covers.
pub const WINDOW: u32 = 30;

/// A gap this long is a page that was hidden or asleep, not a slow frame. Two in a row are taken as
/// slow drawing after all.
const PAUSE_MS: f64 = 1000.0;

/// What a running scene may cost.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameBudget {
    /// The most frames drawn in a second.
    pub max_fps: f64,
    /// Bloom and depth of field go off when the mean time between frames is above this.
    pub effects_off_above_ms: f64,
}

impl Default for FrameBudget {
    fn default() -> Self {
        Self {
            max_fps: 30.0,
            effects_off_above_ms: 40.0,
        }
    }
}

impl FrameBudget {
    /// The budget for two saved numbers. One that makes no sense gives its default.
    pub fn from_saved(max_fps: f64, effects_off_above_ms: f64) -> Self {
        let default = Self::default();
        let sane = |value: f64, low: f64, high: f64, fallback: f64| {
            if (low..=high).contains(&value) {
                value
            } else {
                fallback
            }
        };
        Self {
            max_fps: sane(max_fps, 1.0, 120.0, default.max_fps),
            effects_off_above_ms: sane(
                effects_off_above_ms,
                1.0,
                10_000.0,
                default.effects_off_above_ms,
            ),
        }
    }

    /// The least time between two drawn frames. Two milliseconds of slack let a screen refresh that
    /// comes a touch early still count.
    fn min_gap_ms(self) -> f64 {
        1000.0 / self.max_fps - 2.0
    }

    /// The mean time between frames that is too slow. A low frame limit makes frames far apart on
    /// purpose, so the limit's own pace is never held against the scene.
    fn slow_above_ms(self) -> f64 {
        self.effects_off_above_ms.max(1200.0 / self.max_fps)
    }
}

/// One frame to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tick {
    /// How far the scene's clock moves, in seconds. A long pause moves it by a tenth at most.
    pub advance_s: f64,
    /// The time since the last drawn frame.
    pub interval_ms: f64,
}

/// Decides, at each screen refresh, whether a frame is due, and adds up how slow they come.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pace {
    last_draw: f64,
    sum_ms: f64,
    frames: u32,
    after_pause: bool,
}

impl Pace {
    /// A run that starts at `now_ms`.
    pub fn starting(now_ms: f64) -> Self {
        Self {
            last_draw: now_ms,
            ..Self::default()
        }
    }

    /// The frame due at `now_ms`, or `None` while the budget says to wait.
    pub fn tick(&mut self, now_ms: f64, budget: FrameBudget) -> Option<Tick> {
        let interval_ms = now_ms - self.last_draw;
        if interval_ms < budget.min_gap_ms() {
            return None;
        }
        self.last_draw = now_ms;
        Some(Tick {
            advance_s: interval_ms.min(100.0) / 1000.0,
            interval_ms,
        })
    }

    /// Count one frame drawn with the light effects on. `true` when the last [`WINDOW`] of them
    /// were too slow on average, which is when the effects go off.
    pub fn too_slow(&mut self, interval_ms: f64, budget: FrameBudget) -> bool {
        if interval_ms >= PAUSE_MS && !self.after_pause {
            self.after_pause = true;
            self.sum_ms = 0.0;
            self.frames = 0;
            return false;
        }
        self.after_pause = interval_ms >= PAUSE_MS;
        self.sum_ms += interval_ms;
        self.frames += 1;
        if self.frames < WINDOW {
            return false;
        }
        let mean = self.sum_ms / f64::from(self.frames);
        self.sum_ms = 0.0;
        self.frames = 0;
        mean > budget.slow_above_ms()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Refreshes `every_ms` apart for `seconds`; how many frames were drawn.
    fn drawn(every_ms: f64, seconds: f64, budget: FrameBudget) -> u32 {
        let mut pace = Pace::starting(0.0);
        let mut now = 0.0;
        let mut frames = 0;
        while now < seconds * 1000.0 {
            now += every_ms;
            frames += u32::from(pace.tick(now, budget).is_some());
        }
        frames
    }

    /// Whether `count` frames `interval_ms` apart ever switch the effects off.
    fn drops(interval_ms: f64, count: u32, budget: FrameBudget) -> bool {
        let mut pace = Pace::starting(0.0);
        (0..count).any(|_| pace.too_slow(interval_ms, budget))
    }

    #[test]
    fn the_defaults_are_the_numbers_of_the_trial() {
        let budget = FrameBudget::default();
        assert_eq!((budget.max_fps, budget.effects_off_above_ms), (30.0, 40.0));
    }

    #[test]
    fn no_more_frames_are_drawn_than_the_limit_on_any_screen() {
        for refresh in [1000.0 / 60.0, 1000.0 / 120.0, 1000.0 / 144.0, 1000.0 / 30.0] {
            let frames = drawn(refresh, 10.0, FrameBudget::default());
            assert!((285..=302).contains(&frames), "{refresh} ms: {frames}");
        }
        let budget = FrameBudget::from_saved(15.0, 40.0);
        let frames = drawn(1000.0 / 60.0, 10.0, budget);
        assert!((145..=151).contains(&frames), "{frames}");
    }

    #[test]
    fn the_effects_go_off_above_the_threshold_and_only_after_a_whole_window() {
        let budget = FrameBudget::default();
        assert!(
            !drops(33.4, 3000, budget),
            "the frame limit's own pace is fine"
        );
        assert!(!drops(39.0, 3000, budget));
        assert!(!drops(41.0, WINDOW - 1, budget));
        assert!(drops(41.0, WINDOW, budget));
    }

    #[test]
    fn one_slow_frame_among_good_ones_changes_nothing() {
        let mut pace = Pace::starting(0.0);
        let budget = FrameBudget::default();
        assert!((0..300).all(|n| {
            let interval = if n % WINDOW == 7 { 200.0 } else { 33.3 };
            !pace.too_slow(interval, budget)
        }));
    }

    #[test]
    fn a_hidden_window_or_a_nap_is_not_a_slow_machine() {
        let budget = FrameBudget::default();
        let mut pace = Pace::starting(0.0);
        assert!((0..300).all(|n| {
            let interval = if n % 20 == 3 { 600_000.0 } else { 33.3 };
            !pace.too_slow(interval, budget)
        }));
        assert!(
            drops(1500.0, WINDOW + 1, budget),
            "a machine that needs a second for every frame does lose its effects"
        );
    }

    #[test]
    fn a_low_frame_limit_does_not_switch_the_effects_off_by_itself() {
        let budget = FrameBudget::from_saved(15.0, 40.0);
        assert!(!drops(1000.0 / 15.0, 3000, budget));
        assert!(drops(90.0, WINDOW, budget));
    }

    #[test]
    fn a_long_pause_moves_the_scene_by_a_tenth_of_a_second_at_most() {
        let mut pace = Pace::starting(0.0);
        let tick = pace.tick(60_000.0, FrameBudget::default());
        assert_eq!(tick.map(|t| t.advance_s), Some(0.1));
    }

    #[test]
    fn saved_numbers_that_make_no_sense_give_the_defaults() {
        for bad in [0.0, -5.0, f64::NAN, f64::INFINITY, 1e9] {
            assert_eq!(FrameBudget::from_saved(bad, bad), FrameBudget::default());
        }
        let own = FrameBudget::from_saved(24.0, 80.0);
        assert_eq!((own.max_fps, own.effects_off_above_ms), (24.0, 80.0));
    }
}
