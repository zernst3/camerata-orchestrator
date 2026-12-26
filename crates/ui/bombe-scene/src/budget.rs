//! The frame budget: how often a running scene is drawn, and when its light effects are dropped.
//!
//! Plain arithmetic with no browser in it. The app's own tests compile this file too
//! (`crates/ui/src/bombe_bg/scene_file.rs`), so it runs in every test run.

/// How many drawn frames one judgement of the budget covers.
pub const WINDOW: u32 = 30;

/// A gap this long is a page that was hidden or asleep, not a slow frame. Two in a row are taken as
/// slow drawing after all.
const PAUSE_MS: f64 = 1000.0;

/// The longest time between two refreshes that is taken for the screen's own: 30 Hz, with some
/// slack. Anything longer is a computer that is late.
const SLOWEST_SCREEN_MS: f64 = 34.0;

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

    /// The mean time between frames that is too slow, on a screen that refreshes every
    /// `refresh_ms`. A low frame limit makes frames far apart on purpose, and a frame can only come
    /// on a refresh, so the pace this screen can give, and a fifth more, is never held against the
    /// scene.
    fn slow_above_ms(self, refresh_ms: Option<f64>) -> f64 {
        let limit = 1000.0 / self.max_fps;
        let pace = refresh_ms.map_or(limit, |refresh| {
            limit.max((self.min_gap_ms() / refresh).ceil() * refresh)
        });
        self.effects_off_above_ms.max(pace * 1.2)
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
    last_refresh: f64,
    /// The last refresh was let go by without drawing. The gap after such a one is the screen's
    /// own; the gap after a drawing also holds the time the drawing took.
    waited: bool,
    /// The screen's own gaps in this window: their sum and their number.
    refreshes_ms: f64,
    refreshes: u32,
    sum_ms: f64,
    frames: u32,
    after_pause: bool,
}

impl Pace {
    /// A run that starts at `now_ms`.
    pub fn starting(now_ms: f64) -> Self {
        Self {
            last_draw: now_ms,
            last_refresh: now_ms,
            ..Self::default()
        }
    }

    /// The frame due at `now_ms`, or `None` while the budget says to wait.
    pub fn tick(&mut self, now_ms: f64, budget: FrameBudget) -> Option<Tick> {
        let interval_ms = now_ms - self.last_draw;
        let refresh_ms = now_ms - std::mem::replace(&mut self.last_refresh, now_ms);
        if self.waited && refresh_ms <= SLOWEST_SCREEN_MS {
            self.refreshes_ms += refresh_ms;
            self.refreshes += 1;
        }
        self.waited = interval_ms < budget.min_gap_ms();
        if self.waited {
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
            self.next_window();
            return false;
        }
        self.after_pause = interval_ms >= PAUSE_MS;
        self.sum_ms += interval_ms;
        self.frames += 1;
        if self.frames < WINDOW {
            return false;
        }
        let mean = self.sum_ms / f64::from(self.frames);
        let refresh = (self.refreshes > 0).then(|| self.refreshes_ms / f64::from(self.refreshes));
        self.next_window();
        mean > budget.slow_above_ms(refresh)
    }

    fn next_window(&mut self) {
        (self.sum_ms, self.frames) = (0.0, 0);
        (self.refreshes_ms, self.refreshes) = (0.0, 0);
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

    /// Whether the effects go off within a minute on a screen of `hz`, when a frame that is due
    /// misses `late` refreshes: once in every window, or each time.
    fn drops_on(hz: f64, max_fps: f64, late: u32, each_time: bool) -> bool {
        let budget = FrameBudget::from_saved(max_fps, 40.0);
        let mut pace = Pace::starting(0.0);
        let (mut refresh, mut frames, mut missed) = (0_u32, 0_u32, 0_u32);
        let mut drawn_at = 0.0;
        while f64::from(refresh) < 60.0 * hz {
            refresh += 1;
            let now = f64::from(refresh) * 1000.0 / hz;
            let due = now - drawn_at >= budget.min_gap_ms();
            if due && missed < late && (each_time || frames % WINDOW == 7) {
                missed += 1;
                continue;
            }
            if let Some(tick) = pace.tick(now, budget) {
                (drawn_at, missed) = (now, 0);
                frames += 1;
                if pace.too_slow(tick.interval_ms, budget) {
                    return true;
                }
            }
        }
        false
    }

    /// A frame can only come on a refresh of the screen, so 24 a second on a 60 Hz screen are 50 ms
    /// apart on the fastest computer there is.
    #[test]
    fn a_fast_computer_keeps_the_effects_on_every_screen() {
        for hz in [50.0, 59.94, 60.0, 72.0, 75.0, 100.0, 120.0, 144.0] {
            for max_fps in [15.0, 24.0, 30.0] {
                for late in [0, 1] {
                    assert!(
                        !drops_on(hz, max_fps, late, false),
                        "{max_fps} at {hz} Hz, {late} late refresh in each window"
                    );
                }
            }
        }
    }

    #[test]
    fn a_computer_that_misses_a_refresh_each_time_loses_the_effects() {
        for (hz, max_fps) in [(59.94, 24.0), (60.0, 30.0), (75.0, 30.0), (50.0, 30.0)] {
            assert!(drops_on(hz, max_fps, 1, true), "{max_fps} at {hz} Hz");
        }
    }

    /// Its frames are held back between two drawings too, which must not pass for a slow screen.
    #[test]
    fn a_slow_computer_is_not_taken_for_a_slow_screen() {
        let budget = FrameBudget::default();
        let mut pace = Pace::starting(0.0);
        let mut now = 0.0;
        assert!((0..2 * WINDOW).any(|_| {
            now += 20.0;
            assert_eq!(pace.tick(now, budget), None);
            now += 45.0;
            let tick = pace.tick(now, budget).expect("a frame is due");
            pace.too_slow(tick.interval_ms, budget)
        }));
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
