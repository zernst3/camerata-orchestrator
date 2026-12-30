//! Times of schedules in the form of cron: whether such a time exists at all and ever comes.
//!
//! A sign that not every program reads (`L`, `W`, `#`, `?`, `H`) makes the time one that is not
//! judged.

use super::starts::{at, Time};

/// What is wrong with a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// Hour 24, or minute 60.
    NoTime,
    /// The 30th of February.
    NeverComes,
}

impl Fault {
    pub fn words(self) -> &'static str {
        match self {
            Fault::NoTime => "the time of the schedule doesn't exist",
            Fault::NeverComes => "the time of the schedule never comes",
        }
    }
}

/// One field of a time. Each stands in one place, so that two are the same when their addresses are.
pub(super) struct Field {
    low: u32,
    high: u32,
    names: &'static [&'static str],
}

static SECOND: Field = Field {
    low: 0,
    high: 59,
    names: &[],
};
pub(super) static MINUTE: Field = Field {
    low: 0,
    high: 59,
    names: &[],
};
pub(super) static HOUR: Field = Field {
    low: 0,
    high: 23,
    names: &[],
};
pub(super) static DAY: Field = Field {
    low: 1,
    high: 31,
    names: &[],
};
pub(super) static MONTH: Field = Field {
    low: 1,
    high: 12,
    names: &[
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ],
};
/// Sunday is 0 or 7.
pub(super) static WEEKDAY: Field = Field {
    low: 0,
    high: 7,
    names: &["sun", "mon", "tue", "wed", "thu", "fri", "sat"],
};

/// What one field says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Said {
    Numbers(Vec<u32>),
    /// A number that the field can't have.
    Wrong,
    /// In a form that is not read.
    NotRead,
}

impl Field {
    fn number(&self, text: &str) -> Option<u32> {
        if let Ok(number) = text.parse() {
            return Some(number);
        }
        let lower = text.to_ascii_lowercase();
        let i = self.names.iter().position(|n| {
            lower == *n || (lower.starts_with(n) && lower.chars().all(char::is_alphabetic))
        })?;
        u32::try_from(i).ok().map(|i| i + self.low)
    }

    pub(super) fn read(&self, text: &str) -> Said {
        let mut all = Vec::new();
        for item in text.split(',').map(str::trim) {
            let (range, step) = match item.split_once('/') {
                None => (item, None),
                Some((range, step)) => match step.parse::<u32>() {
                    Ok(0) => return Said::Wrong,
                    Ok(step) => (range, Some(step)),
                    Err(_) => return Said::NotRead,
                },
            };
            let (from, to) = if range == "*" {
                (self.low, self.high)
            } else if let Some((from, to)) = range.split_once('-') {
                match (self.number(from), self.number(to)) {
                    (Some(from), Some(to)) => (from, to),
                    _ => return Said::NotRead,
                }
            } else {
                match self.number(range) {
                    // `5/10`: from the fifth on.
                    Some(from) if step.is_some() => (from, self.high.max(from)),
                    Some(one) => (one, one),
                    None => return Said::NotRead,
                }
            };
            if from < self.low || from > self.high || to > self.high {
                return Said::Wrong;
            }
            if from > to {
                // Friday to Monday: some programs go round, others refuse it.
                return Said::NotRead;
            }
            let step = usize::try_from(step.unwrap_or(1)).unwrap_or(usize::MAX);
            all.extend((from..=to).step_by(step));
        }
        Said::Numbers(all)
    }
}

/// Judge the fields of one time. `None` when a field is not read.
pub(super) fn judge(fields: &[(&Field, &str)]) -> Option<Option<Fault>> {
    let said: Vec<Said> = fields
        .iter()
        .map(|(field, text)| field.read(text))
        .collect();
    if said.contains(&Said::Wrong) {
        return Some(Some(Fault::NoTime));
    }
    if said.contains(&Said::NotRead) {
        return None;
    }
    let of = |wanted: &Field| {
        let mut all = fields.iter().zip(&said);
        all.find_map(|((field, _), said)| match said {
            Said::Numbers(numbers) if std::ptr::eq(*field, wanted) => Some(numbers.clone()),
            _ => None,
        })
    };
    let (days, months) = (of(&DAY)?, of(&MONTH)?);
    // With a day of the week as well, the time comes on either in most programs.
    let is_week = |(field, text): &(&Field, &str)| std::ptr::eq(*field, &WEEKDAY) && *text != "*";
    let first = days.iter().min().copied().unwrap_or(1);
    let longest = |month: &u32| match month {
        2 => 29,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let comes = fields.iter().any(is_week) || months.iter().any(|m| first <= longest(m));
    Some((!comes).then_some(Fault::NeverComes))
}

/// How the program that reads a time wants it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Form {
    /// Five fields, no more.
    Five,
    /// A sixth field in front may give the seconds.
    SecondsFirst,
}

/// `0 3 * * *`. The outer `None` stands for a text that is not judged.
pub(super) fn of_text(text: &str, form: Form) -> Option<Option<Fault>> {
    let is_sign = |c: char| c.is_ascii_alphanumeric() || " */,-".contains(c);
    let fields: Vec<&str> = text.split_whitespace().collect();
    let starts_well = fields
        .first()?
        .starts_with(|c: char| c == '*' || c.is_ascii_digit());
    if !starts_well || !text.chars().all(is_sign) {
        return None;
    }
    let names = [&MINUTE, &HOUR, &DAY, &MONTH, &WEEKDAY];
    let with = |from: usize| names.into_iter().zip(fields[from..].iter().copied());
    match (fields.len(), form) {
        (5, _) => judge(&with(0).collect::<Vec<_>>()),
        (6, Form::SecondsFirst) => match SECOND.read(fields[0]) {
            Said::Wrong => Some(Some(Fault::NoTime)),
            Said::NotRead => None,
            Said::Numbers(_) => judge(&with(1).collect::<Vec<_>>()),
        },
        (3 | 4 | 6, Form::Five) => Some(Some(Fault::NoTime)),
        _ => None,
    }
}

/// A time that is judged, with the sentence it stands in left out.
pub(super) fn time(text: &str, form: Form, path: &str, line: usize) -> Option<Time> {
    Some(Time {
        fault: of_text(text, form)?,
        written: text.split_whitespace().collect::<Vec<_>>().join(" "),
        place: at(path, line),
    })
}

/// What stands in front of a time in JavaScript and TypeScript, all of it up to the quote.
const IN_CODE: [&str; 9] = [
    "cron.schedule(",
    "Cron.schedule(",
    "cron(",
    "Cron(",
    "CronJob(",
    "scheduleJob(",
    "cron:",
    "cronTime:",
    "cronExpression:",
];
const IN_PYTHON: [&str; 1] = ["from_crontab("];
/// The keys of a host's settings, in YAML, TOML and JSON.
const IN_SETTINGS: [&str; 6] = [
    "schedule:",
    "schedule =",
    "\"schedule\":",
    "cronSchedule:",
    "cronSchedule =",
    "\"cronSchedule\":",
];

/// Calls that take the parts of a time as an object.
const WITH_PARTS: [&str; 5] = [
    "scheduleJob(",
    "crons.hourly(",
    "crons.daily(",
    "crons.weekly(",
    "crons.monthly(",
];

/// `scheduleJob({ hour: 24, minute: 0 }, send)`, by the text behind the bracket. A month counts from 0
/// there, so it isn't judged. The outer `None` stands for a call without such numbers.
fn of_parts(text: &str) -> Option<(String, Option<Fault>)> {
    let (before, inner) = text.split_once('{')?;
    // The object is the first value, or stands behind the name of the job.
    if before.contains([')', ';', '>']) {
        return None;
    }
    let (inner, _) = inner.split_once('}')?;
    let parts = inner.split(',').filter_map(|part| {
        let (key, value) = part.split_once(':')?;
        let field = match key.trim() {
            "hour" | "hourUTC" => &HOUR,
            "minute" | "minuteUTC" => &MINUTE,
            "second" => &SECOND,
            "date" | "day" => &DAY,
            _ => return None,
        };
        let value = value.trim();
        let is_number = !value.is_empty() && value.chars().all(|c| c.is_ascii_digit());
        is_number.then_some((field, value))
    });
    let parts: Vec<(&Field, &str)> = parts.collect();
    if parts.is_empty() {
        return None;
    }
    let written = inner.split_whitespace().collect::<Vec<_>>().join(" ");
    Some((written.chars().take(120).collect(), judge(&parts)?))
}

/// Every time that stands in code and in the settings of a host. Those of `vercel.json`, workflows,
/// SQL and Python's own forms come from their readers.
pub(super) fn read((path, text): &(String, String)) -> Vec<Time> {
    let file = path.rsplit('/').next().unwrap_or(path);
    let is_yaml = file.ends_with(".yml") || file.ends_with(".yaml");
    let is_host = matches!(file, "netlify.toml" | "railway.toml" | "railway.json")
        || (is_yaml && (text.contains("kind: CronJob") || text.contains("type: cron")));
    let (signs, form): (&[&str], Form) = if crate::client_server::syntax::is_ecma(path) {
        (&IN_CODE, Form::SecondsFirst)
    } else if file.ends_with(".py") {
        (&IN_PYTHON, Form::Five)
    } else if is_host {
        (&IN_SETTINGS, Form::Five)
    } else {
        return Vec::new();
    };
    let mut found: Vec<Time> = Vec::new();
    for sign in signs {
        for (i, _) in text.match_indices(sign) {
            let before = &text[..i];
            let start = before.rfind('\n').map_or(0, |i| i + 1);
            let before = before[start..].trim_start();
            let is_comment = ["//", "*", "#"].iter().any(|s| before.starts_with(s));
            // `isacron(` is another function; `nodeCron.schedule(` is the same.
            let goes_on = sign.starts_with('c')
                && before.ends_with(|c: char| c.is_alphanumeric() || c == '_');
            let from = i + sign.len();
            let Some(written) = quoted(&text[from..]).filter(|_| !is_comment && !goes_on) else {
                continue;
            };
            let line = 1 + text[..from].matches('\n').count();
            // Older versions of one package count the months from 0.
            let from_zero = matches!(*sign, "CronJob(" | "cronTime:");
            let one = time(written, form, path, line);
            found.extend(one.filter(|t| !(from_zero && t.fault == Some(Fault::NeverComes))));
        }
    }
    if crate::client_server::syntax::is_ecma(path) {
        for (i, sign) in WITH_PARTS.iter().flat_map(|sign| text.match_indices(sign)) {
            let line = 1 + text[..i].matches('\n').count();
            let start = text[..i].rfind('\n').map_or(0, |i| i + 1);
            let start = text[start..].trim_start();
            if ["//", "*"].iter().any(|s| start.starts_with(s)) {
                continue;
            }
            found.extend(
                of_parts(&text[i + sign.len()..]).map(|(written, fault)| Time {
                    written,
                    fault,
                    place: at(path, line),
                }),
            );
        }
    }
    found.sort_by_key(|t| t.place.line);
    found.dedup();
    found
}

/// The text in quotes that `text` starts with. `cron: '0 3 * * *'` and `schedule(\n  "0 3 * * *"`.
pub(super) fn quoted(text: &str) -> Option<&str> {
    let text = text.trim_start();
    let quote = text
        .chars()
        .next()
        .filter(|c| matches!(c, '"' | '\'' | '`'))?;
    let (inner, _) = text[1..].split_once(quote)?;
    (!inner.contains('\n')).then_some(inner)
}
