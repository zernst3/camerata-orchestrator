//! Each library has planted faults and, beside each, the same code written correctly.

mod bullmq;
mod compare;
mod handed_on;
mod inngest;
mod last_look;
mod long;
mod mentions;
mod nest;
mod notes;
mod pattern;
mod python;
mod reach;
mod socket_io;
mod supabase;
mod usable_address;
mod usable_alias;
mod usable_answers;
mod usable_by_name_only;
mod usable_changed;
mod usable_components;
mod usable_components_open;
mod usable_connections;
mod usable_data_files;
mod usable_documents;
mod usable_fields;
mod usable_given_by_callers;
mod usable_handed;
mod usable_jobs;
mod usable_kept;
mod usable_later;
mod usable_left_alone;
mod usable_left_alone_python;
mod usable_lists;
mod usable_lost;
mod usable_models;
mod usable_newer;
mod usable_on_the_way;
mod usable_own_fields;
mod usable_page;
mod usable_page_events;
mod usable_python_received;
mod usable_python_rest;
mod usable_python_ways;
mod usable_received;
mod usable_rest;
mod usable_review_1;
mod usable_review_2;
mod usable_review_2_python;
mod usable_review_3;
mod usable_review_4;
mod usable_review_4_more;
mod usable_same_words;
mod usable_sent_on;
mod usable_sent_on_web;
mod usable_sockets;
mod usable_tasks;
mod usable_test_code;
mod usable_types;
mod usable_unions;
mod usable_way_out;
mod usable_ways;
mod usable_wrapped;
mod whole_app;

use super::compare::Outcome;
use super::{read, Comparison, Difference, Lists, Source};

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

/// The two differences of a sender and a receiver that look like each other's other end.
pub(super) fn linked(why: &str, sent: &str, received: &str) -> Vec<String> {
    vec![
        format!("NobodyReceives: {sent} / {why}: {received}"),
        format!("NobodySends: {received} / {why}: {sent}"),
    ]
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

    /// Every difference: `NobodyReceives: a.ts:3 Sends orders#payed`, and what it is linked to.
    pub(super) fn differences(&self) -> Vec<String> {
        let places = |ends: &[usize]| {
            let all: Vec<String> = ends.iter().map(|e| self.at(*e)).collect();
            all.join(", ")
        };
        let line = |d: &Difference| {
            let alike = d.alike.as_ref();
            let alike = alike.map(|a| format!(" / {:?}: {}", a.why, places(&a.ends)));
            format!(
                "{:?}: {}{}",
                d.kind,
                places(&d.ends),
                alike.unwrap_or_default()
            )
        };
        let mut lines: Vec<String> = self.found.differences.iter().map(line).collect();
        lines.sort();
        lines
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

    /// The causes of what nobody can tell. Which fields weren't compared is tested by itself.
    pub(super) fn notes(&self) -> Vec<String> {
        let notes = super::notes(&self.lists, &self.found).into_iter();
        let notes = notes.filter(|note| !note.cause.starts_with("the fields of messages"));
        notes.map(|note| note.cause).collect()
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
