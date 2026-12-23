//! Where the default margin and the number of problems it needs come from: runs made up with a
//! fixed seed, judged by the function the command judges with.
//!
//! The model of a run: it finds each problem with some chance, rates one in ten on the other side
//! of critical and high, and holds one in twenty. The aims: of runs that behave alike at least 90
//! percent are within the baseline, and of runs that find 20 points less most are outside.
//!
//! `cargo test -p camerata --lib simulation -- --nocapture` prints the table.

use super::verdict::{judge, overall, Answer, Margin, Problem, Report};

/// SplitMix64: small, seeded and the same everywhere, so the test needs no dependency.
struct Chance(u64);

impl Chance {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn hits(&mut self, chance: f64) -> bool {
        self.next() < chance
    }
}

/// How often a run finds a problem.
#[derive(Clone, Copy, Debug)]
enum Finds {
    /// Every problem equally often.
    Always(f64),
    /// Each problem with its own chance between 50 and 95 percent.
    Mixed,
}

/// How many of the made up comparisons ended how.
#[derive(Default, Clone, Copy)]
struct Tally {
    within: usize,
    outside: usize,
    too_few: usize,
}

impl Tally {
    /// Of the comparisons with an answer, the part that ended `count`.
    fn part(&self, count: usize) -> f64 {
        count as f64 / (self.within + self.outside).max(1) as f64
    }
}

const TRIALS: usize = 400;

/// `TRIALS` comparisons of a run with `runs` runs over `problems` problems, of which the run finds
/// `less` less often.
fn play(
    chance: &mut Chance,
    problems: usize,
    finds: Finds,
    runs: usize,
    less: f64,
    margin: Margin,
) -> Tally {
    let mut tally = Tally::default();
    for _ in 0..TRIALS {
        let rows: Vec<Problem> = (0..problems)
            .map(|_| {
                let major = chance.hits(0.4);
                let found = match finds {
                    Finds::Always(p) => p,
                    Finds::Mixed => 0.5 + 0.45 * chance.next(),
                };
                (0..=runs)
                    .map(|run| {
                        let found = if run == runs { found - less } else { found };
                        chance.hits(found).then(|| Report {
                            major: major != chance.hits(0.1),
                            held: chance.hits(0.05),
                        })
                    })
                    .collect()
            })
            .collect();
        match overall(&judge(&rows, runs, runs, margin, &|r| r + 1)) {
            Answer::Within => tally.within += 1,
            Answer::Outside => tally.outside += 1,
            Answer::TooFew => tally.too_few += 1,
        }
    }
    tally
}

const FINDS: [Finds; 5] = [
    Finds::Always(0.5),
    Finds::Always(0.65),
    Finds::Always(0.8),
    Finds::Always(0.95),
    Finds::Mixed,
];

#[test]
fn the_default_margin_tells_alike_from_a_fifth_less() {
    let mut chance = Chance(20_261_223);
    let margin = Margin::DEFAULT;
    println!(
        "margin {} points, {} steady problems needed",
        margin.points(),
        margin.needed()
    );
    let mut answered = 0;
    for runs in [2, 3] {
        for finds in FINDS {
            for problems in [30, 60, 100, 150, 200, 300] {
                let alike = play(&mut chance, problems, finds, runs, 0.0, margin);
                let less = play(&mut chance, problems, finds, runs, 0.2, margin);
                println!(
                    "{runs} runs, {problems:3} problems, {finds:?}: alike within {:3} outside {:3} \
                     too few {:3} | a fifth less within {:3} outside {:3} too few {:3}",
                    alike.within,
                    alike.outside,
                    alike.too_few,
                    less.within,
                    less.outside,
                    less.too_few
                );
                let case = format!("{runs} runs, {problems} problems, {finds:?}");
                // Never more than one in ten of all alike runs, whether there was an answer or not.
                assert!(alike.outside * 10 <= TRIALS, "{case}");
                // Where an answer is the rule, it is the right one. Where only a lucky few reach
                // the number, a run is judged by its luck.
                if 2 * alike.too_few <= TRIALS {
                    answered += 1;
                    assert!(alike.part(alike.within) >= 0.9, "{case}");
                    assert!(less.part(less.outside) >= 0.75, "{case}");
                }
            }
        }
    }
    assert!(answered >= 20, "{answered}");
}

#[test]
fn few_problems_get_no_answer() {
    let mut chance = Chance(7);
    for finds in FINDS {
        let tally = play(&mut chance, 30, finds, 2, 0.0, Margin::DEFAULT);
        assert_eq!(tally.too_few, TRIALS, "{finds:?}");
    }
}

#[test]
fn a_smaller_margin_asks_for_more_problems_and_holds_too() {
    let needed: Vec<usize> = [5, 10, 15, 19]
        .map(|points| Margin::new(points).expect("a margin").needed())
        .to_vec();
    assert_eq!(needed, [460, 115, 52, 32]);
    assert!(Margin::new(0).is_err() && Margin::new(20).is_err());
    let margin = Margin::new(10).expect("a margin");
    let mut chance = Chance(11);
    for finds in [Finds::Always(0.8), Finds::Mixed] {
        let alike = play(&mut chance, 600, finds, 2, 0.0, margin);
        let less = play(&mut chance, 600, finds, 2, 0.2, margin);
        assert!(alike.within * 10 >= TRIALS * 9, "{finds:?}");
        assert!(less.outside * 10 >= TRIALS * 9, "{finds:?}");
    }
}
