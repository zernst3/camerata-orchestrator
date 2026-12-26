//! What moves in the scene and how: the drums, the lamps, the camera. And how large it is drawn.
//!
//! Plain arithmetic with no browser in it; the app's own tests compile this file too.

use std::f64::consts::TAU;

/// The letters on a drum, and so the steps of one turn.
pub const LETTERS: u8 = 26;

/// The scene's second that every fixed picture shows.
pub const PICTURE_AT_S: f64 = 12.0;

/// The most pixels drawn in one frame; a larger window shows them stretched. The trial's numbers
/// were measured at 1440 by 900, and the cost of a frame grows with its pixels.
const MAX_PIXELS: f64 = 1920.0 * 1200.0;

/// How far a drum has turned `t` seconds in: always a whole letter, never in between.
pub fn drum_letter(t: f64, letters_per_s: f64, start: u8) -> u8 {
    let steps = (t * letters_per_s).floor() as i64 + i64::from(start);
    steps.rem_euclid(i64::from(LETTERS)) as u8
}

/// Whether status lamp `n` is lit: the first burns while the machine runs, the others blink.
pub fn lamp_lit(running: bool, t: f64, n: usize) -> bool {
    running && (n == 0 || ((t * 3.0 + n as f64).floor() as i64) % 2 != 0)
}

/// Where the camera stands on its circle around the machine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// In radians; 0 is straight in front.
    pub angle: f64,
    /// Added to the camera's height.
    pub lift: f64,
}

/// The accepted view.
pub const REST: Pose = Pose {
    angle: 0.55,
    lift: 0.0,
};

/// The camera after drifting for `t` seconds: a slow sway from [`REST`] to one side and
/// back, up to about six degrees.
pub fn drift(t: f64) -> Pose {
    Pose {
        angle: REST.angle + 0.05 * (1.0 - (t * TAU / 90.0).cos()),
        lift: 0.12 * (1.0 - (t * TAU / 70.0).cos()),
    }
}

/// The size to draw at for a canvas of `width` by `height` page pixels: the same, or smaller with
/// the same proportions once that is more than [`MAX_PIXELS`]. Never empty.
pub fn drawing_size(width: i32, height: i32) -> (u32, u32) {
    let (w, h) = (f64::from(width.max(1)), f64::from(height.max(1)));
    let scale = (MAX_PIXELS / (w * h)).sqrt().min(1.0);
    let side = |v: f64| ((v * scale).floor() as u32).max(1);
    (side(w), side(h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drum_moves_by_whole_letters_and_comes_round() {
        assert_eq!(drum_letter(0.0, 10.0, 5), 5);
        assert_eq!(drum_letter(0.099, 10.0, 5), 5, "nothing in between");
        assert_eq!(drum_letter(0.1, 10.0, 5), 6);
        assert_eq!(drum_letter(2.6, 10.0, 5), 5, "one whole turn");
        assert_eq!(drum_letter(1.0, 1.0, 25), 0);
    }

    #[test]
    fn the_lamps_are_dark_unless_the_machine_runs() {
        for tenth in 0..100 {
            let t = f64::from(tenth) / 10.0;
            assert!((0..3).all(|n| !lamp_lit(false, t, n)));
            assert!(lamp_lit(true, t, 0), "the first burns all the time");
            assert_ne!(lamp_lit(true, t, 1), lamp_lit(true, t, 2));
        }
    }

    #[test]
    fn the_fixed_picture_of_a_running_machine_has_a_blinking_lamp_lit() {
        assert!((1..3).any(|n| lamp_lit(true, PICTURE_AT_S, n)));
    }

    #[test]
    fn the_drift_starts_at_the_accepted_view_and_stays_slow_and_near() {
        assert_eq!(drift(0.0), REST);
        let mut before = drift(0.0);
        for frame in 1..(30 * 600) {
            let pose = drift(f64::from(frame) / 30.0);
            assert!((pose.angle - REST.angle).abs() <= 0.1 + 1e-9);
            assert!((0.0..=0.24 + 1e-9).contains(&pose.lift));
            assert!((pose.angle - before.angle).abs() < 0.0002, "frame {frame}");
            before = pose;
        }
    }

    #[test]
    fn a_window_is_drawn_at_its_size_up_to_the_limit_and_never_empty() {
        assert_eq!(drawing_size(1440, 900), (1440, 900));
        assert_eq!(drawing_size(0, 0), (1, 1));
        assert_eq!(drawing_size(-3, 900), (1, 900));
        let (w, h) = drawing_size(5120, 2880);
        assert!(f64::from(w) * f64::from(h) <= MAX_PIXELS);
        assert!((f64::from(w) / f64::from(h) - 16.0 / 9.0).abs() < 0.01);
    }
}
