//! Each library has planted faults and, beside each, the same code written correctly.

mod compare;
mod inngest;
mod pattern;
mod socket_io;
mod supabase;

use super::compare::Outcome;
use super::{read, Comparison, Lists, Source};

/// What one or more repositories hold, and what the comparison makes of it.
pub(super) struct Seen {
    pub(super) lists: Lists,
    pub(super) found: Comparison,
}

pub(super) fn repos(repos: &[(&str, &[(&str, &str)])]) -> Seen {
    let owned: Vec<(&str, Vec<(String, String)>)> = repos
        .iter()
        .map(|(spec, files)| {
            let files = files.iter();
            let files = files.map(|(p, t)| ((*p).to_string(), (*t).to_string()));
            (*spec, files.collect())
        })
        .collect();
    let sources: Vec<Source<'_>> = owned
        .iter()
        .map(|(spec, files)| Source {
            spec,
            files,
            not_given: &[],
        })
        .collect();
    let lists = read(&sources);
    let found = super::compare(&lists);
    Seen { lists, found }
}

pub(super) fn repo(files: &[(&str, &str)]) -> Seen {
    repos(&[("acme/shop", files)])
}

impl Seen {
    fn at(&self, end: usize) -> String {
        let end = &self.lists.ends[end];
        let channel = end.channel.to_string();
        let channel = if channel == "*" {
            String::new()
        } else {
            format!("{channel}#")
        };
        let proven = if end.proven { "" } else { "?" };
        let place = &end.place;
        format!(
            "{}:{} {:?} {channel}{}{proven}",
            place.file, place.line, end.side, end.name
        )
    }

    /// Every end of roads whose name holds `road`: `a.ts:3 Sends orders#paid`.
    pub(super) fn ends(&self, road: &str) -> Vec<String> {
        let all = self.lists.ends.iter().enumerate();
        let mut lines: Vec<String> = all
            .filter(|(_, end)| end.road.name.contains(road))
            .map(|(at, _)| self.at(at))
            .collect();
        lines.sort();
        lines
    }

    /// Every difference: `Spelling: a.ts:3 Sends orders#payed / b.ts:4 Receives orders#paid`.
    pub(super) fn differences(&self) -> Vec<String> {
        let places = |ends: &[usize]| {
            let all: Vec<String> = ends.iter().map(|e| self.at(*e)).collect();
            all.join(", ")
        };
        self.found
            .differences
            .iter()
            .map(|d| {
                let others = if d.others.is_empty() {
                    String::new()
                } else {
                    format!(" / {}", places(&d.others))
                };
                format!("{:?}: {}{others}", d.kind, places(&d.ends))
            })
            .collect()
    }

    /// Every end that was not compared, with the reason.
    pub(super) fn not_compared(&self) -> Vec<String> {
        let all = self.found.outcomes.iter().enumerate();
        all.filter_map(|(at, outcome)| match outcome {
            Outcome::NotCompared(reason) => Some(format!("{}: {reason}", self.at(at))),
            _ => None,
        })
        .collect()
    }

    /// Everything met or is right by itself, and there was something to compare.
    #[track_caller]
    pub(super) fn is_right(&self) {
        assert!(
            self.found.outcomes.contains(&Outcome::Met),
            "nothing met: {:?}",
            self.ends("")
        );
        assert_eq!(self.differences(), Vec::<String>::new());
        assert_eq!(self.not_compared(), Vec::<String>::new());
    }

    /// No difference, and `end` was not compared for a reason that holds `why`.
    #[track_caller]
    pub(super) fn is_not_compared(&self, end: &str, why: &str) {
        assert_eq!(self.differences(), Vec::<String>::new());
        let all = self.not_compared();
        assert!(
            all.iter().any(|l| l.starts_with(end) && l.contains(why)),
            "{all:#?}\nends: {:#?}",
            self.ends("")
        );
    }
}
