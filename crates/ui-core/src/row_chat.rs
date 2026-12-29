//! What the screens say about the chat conversations kept per row.

use chrono::{Datelike, NaiveDateTime};

/// "today at 10:14 PM", "yesterday at 9:02 AM", "on Nov 2 at 9:02 AM", with the year when it is
/// another one. Both times are the person's own.
pub fn when_words(at: NaiveDateTime, now: NaiveDateTime) -> String {
    let time = at.format("%-I:%M %p");
    if at.date() == now.date() {
        format!("today at {time}")
    } else if now.date().pred_opt() == Some(at.date()) {
        format!("yesterday at {time}")
    } else if at.year() == now.year() {
        format!("on {} at {time}", at.format("%b %-d"))
    } else {
        format!("on {} at {time}", at.format("%b %-d, %Y"))
    }
}

/// "3 questions, last one today at 10:14 PM". `at` is `None` when the time cannot be read.
pub fn questions_words(questions: usize, at: Option<NaiveDateTime>, now: NaiveDateTime) -> String {
    let when = at.map(|at| when_words(at, now));
    match (questions, when) {
        (1, Some(when)) => format!("1 question, {when}"),
        (1, None) => "1 question".to_string(),
        (n, Some(when)) => format!("{n} questions, last one {when}"),
        (n, None) => format!("{n} questions"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(text: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").expect("a time")
    }

    #[test]
    fn the_words_name_how_many_questions_and_when_the_last_was_asked() {
        let now = time("2026-01-01 23:00");
        let of = |n, at: &str| questions_words(n, Some(time(at)), now);
        let last = [
            (
                "2026-01-01 22:14",
                "3 questions, last one today at 10:14 PM",
            ),
            (
                "2025-12-31 09:02",
                "3 questions, last one yesterday at 9:02 AM",
            ),
            (
                "2025-11-02 00:05",
                "3 questions, last one on Nov 2, 2025 at 12:05 AM",
            ),
        ];
        for (at, words) in last {
            assert_eq!(of(3, at), words);
        }
        assert_eq!(of(1, "2026-01-01 22:14"), "1 question, today at 10:14 PM");
        assert_eq!(questions_words(2, None, now), "2 questions");
        assert_eq!(
            when_words(time("2026-03-02 08:00"), time("2026-04-01 08:00")),
            "on Mar 2 at 8:00 AM"
        );
    }
}
