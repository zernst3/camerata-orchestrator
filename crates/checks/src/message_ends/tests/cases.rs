//! Many ways to write what sends and what receives a message, each with all that is said of it.
//! The cases stand in text files: a new way is one more line or one more small app. What is known to be
//! wrong stands there under "Wrong today".

use std::fmt::Display;

use super::{repo, Seen};
use crate::client_server::Place;
use crate::ends_shared::{assert_apps, assert_rows, made_up_apps, word_for};
use crate::message_ends::compare::{Like, Outcome, Reason};
use crate::message_ends::form::{End, OtherEnd, Side};

/// Why nothing is said of an end.
const SILENT: [(&str, &str); 2] = [
    ("TheLibrary", "of the library"),
    ("SameHandler", "an old name"),
];

/// The start of a reason, enough to tell which one it is.
fn start(reason: &str) -> String {
    reason.split(' ').take(8).collect::<Vec<_>>().join(" ")
}

fn at(place: &Place) -> String {
    format!("{}:{}", place.file, place.line)
}

/// `mail#paid`: the channel, when there is one, and the name.
fn named(channel: &dyn Display, name: &dyn Display) -> String {
    match channel.to_string().as_str() {
        "*" => name.to_string(),
        channel => format!("{channel}#{name}"),
    }
}

fn verb(side: Side) -> &'static str {
    match side {
        Side::Sends => "sends",
        Side::Receives => "receives",
    }
}

/// The road, where one library has several.
fn road(name: &str) -> &'static str {
    match name {
        "Socket.IO, server to app" => " to the app",
        "Socket.IO, app to server" => " to the server",
        "Supabase database changes" => " of the database",
        _ => "",
    }
}

/// One line for each end with what became of it, and one for each thing that was not read.
fn in_short(files: &[(&str, &str)]) -> String {
    let Seen { lists, found } = &repo(files);
    let spots = |ends: &[usize]| {
        let all = ends.iter().map(|end| at(&lists.ends[*end].place));
        all.collect::<Vec<_>>().join(", ")
    };
    let differs = |of: usize| {
        let one = &found.differences[of];
        let kinds = [
            ("NobodyReceives", "nobody receives it"),
            ("NobodySends", "nobody sends it"),
        ];
        let mut said = word_for(one.kind, &kinds);
        if let Some(alike) = &one.alike {
            let whys = [
                ("SameSide", "on the same side"),
                ("Spelling", "nearly the name of"),
                ("NotStarted", "not started"),
            ];
            let why = word_for(alike.why, &whys);
            said += &format!(", {why} {}", spots(&alike.ends));
        }
        let texts = [("told in", &one.told), ("text in", &one.beside)];
        for (word, text) in texts {
            if let Some((_, place)) = text {
                said += &format!(", {word} {}", at(place));
            }
        }
        said
    };
    let became = |end: &End, outcome: &Outcome| match outcome {
        Outcome::Met => "met".to_string(),
        Outcome::Silent(why) => word_for(why, &SILENT),
        Outcome::Differs(of) => differs(*of),
        Outcome::NotCompared(Reason::NotRead { place, why, .. }) => {
            format!("can't tell, {} ({})", start(why), at(place))
        }
        Outcome::NotCompared(Reason::MayBe { place, why, .. }) => {
            let why = why.map_or(String::new(), |why| format!(", {}", start(why)));
            format!("can't tell, may be {}{why}", at(place))
        }
        Outcome::NotCompared(Reason::Outside(why)) => match end.other_end {
            OtherEnd::NotStarted(_) => format!("not started, {}", start(why)),
            _ => format!("outside, {}", start(why)),
        },
        Outcome::NotCompared(why) => format!("can't tell, {}", start(&why.to_string())),
    };
    let ends = lists.ends.iter().zip(&found.outcomes);
    let ends = ends.map(|(end, outcome)| {
        format!(
            "{} {} {}{}{}: {}\n",
            at(&end.place),
            verb(end.side),
            named(&end.channel, &end.name),
            road(end.road.name),
            if end.proven { "" } else { " perhaps" },
            became(end, outcome)
        )
    });
    let gaps = lists.gaps.iter().map(|gap| {
        format!(
            "{} may hide what {} {}{}: {}\n",
            at(&gap.place),
            gap.side.map_or("sends or receives", verb),
            named(&gap.channel, &gap.name),
            gap.road.map_or(" of any library", road),
            start(&gap.why)
        )
    });
    ends.chain(gaps).collect()
}

/// Everything that is sent and received in one line. A name without a word behind it has its
/// other end.
fn in_a_row(files: &[(&str, &str)]) -> String {
    let Seen { lists, found } = &repo(files);
    let name = |at: usize| {
        let end = &lists.ends[at];
        let named = named(&end.channel, &end.name);
        named
            .trim_start_matches("mail#")
            .trim_start_matches("/#")
            .to_string()
    };
    let became = |at: usize, outcome: &Outcome| match outcome {
        Outcome::Met => String::new(),
        Outcome::Silent(why) => {
            format!(" {}", word_for(why, &SILENT).replace("an old name", "old"))
        }
        Outcome::Differs(of) => match &found.differences[*of].alike {
            Some(alike) if alike.why == Like::Spelling => {
                format!(" alone ~{}", name(alike.ends[0]))
            }
            Some(alike) => format!(" alone {:?}", alike.why),
            None => " alone".to_string(),
        },
        Outcome::NotCompared(Reason::Outside(_)) => match lists.ends[at].other_end {
            OtherEnd::NotStarted(_) => " not started".to_string(),
            _ => " outside".to_string(),
        },
        Outcome::NotCompared(_) => " open".to_string(),
    };
    let mut said: Vec<(String, Vec<String>)> = Vec::new();
    for (at, outcome) in found.outcomes.iter().enumerate() {
        let end = &lists.ends[at];
        let what = format!("{}{}", verb(end.side), road(end.road.name));
        let mark = if end.proven { "" } else { "?" };
        let one = format!("{}{mark}{}", name(at), became(at, outcome));
        match said.iter_mut().find(|(known, _)| *known == what) {
            Some((_, all)) => all.push(one),
            None => said.push((what, vec![one])),
        }
    }
    said.sort();
    let said = said
        .iter()
        .map(|(what, all)| format!("{what} {}", all.join(", ")));
    said.collect::<Vec<_>>().join("; ")
}

/// The files around a row of `cases/<name>.txt`, with the row in them.
fn around(name: &str, fill: impl Fn(&str) -> String) -> Vec<(String, String)> {
    let frames = made_up_apps(include_str!("cases/frames.txt"));
    let (_, files) = frames
        .into_iter()
        .find(|(title, _)| *title == name)
        .expect("a frame of that name");
    let files = files.into_iter();
    files
        .map(|(path, text)| (fill(path), fill(text.trim_end())))
        .collect()
}

fn said(files: &[(String, String)], say: impl Fn(&[(&str, &str)]) -> String) -> String {
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    say(&files)
}

/// Rows of code that sends or receives.
fn assert_code(name: &str, rows: &str) {
    // ` / ` ends a line of Python.
    let is_python = name.ends_with("python") || name.ends_with("flask");
    assert_rows(rows, |code| {
        let code = match is_python {
            true => code.replace(" / ", "\n"),
            false => code.to_string(),
        };
        let said = said(&around(name, |text| text.replace("CODE", &code)), in_a_row);
        match said.as_str() {
            "" => "nothing".to_string(),
            _ => said,
        }
    });
}

/// What is sent or received and nobody can tell of, `-` for nothing. `by_channel` names the
/// channels.
fn left_open(files: &[(&str, &str)], by_channel: bool) -> String {
    let Seen { lists, found } = &repo(files);
    let ends = lists.ends.iter().zip(&found.outcomes);
    let open = ends.filter(|(_, outcome)| matches!(outcome, Outcome::NotCompared(_)));
    let mut names: Vec<String> = open
        .map(|(end, _)| match by_channel {
            true => end.channel.to_string(),
            false => end.name.to_string(),
        })
        .collect();
    names.sort();
    names.dedup();
    match names.is_empty() {
        true => "-".to_string(),
        false => names.join(", "),
    }
}

/// Rows `path: text` of a file that isn't read as an end.
fn assert_beside(name: &str, rows: &str, by_channel: bool) {
    assert_rows(rows, |row| {
        let (path, text) = row.split_once(": ").expect("`path: text`");
        let text = text.replace("<NL>", "\n");
        let fill = |frame: &str| frame.replace("PATH", path).replace("CODE", &text);
        said(&around(name, fill), |files| left_open(files, by_channel))
    });
}

#[test]
fn small_apps() {
    let text = include_str!("cases/apps.txt")
        .replace("<CR>\n", "\r\n")
        .replace("<LONG>", &"x".repeat(30_000));
    assert_apps(&text, in_short);
}

#[test]
fn a_helper_that_all_receivers_go_through() {
    assert_apps(include_str!("cases/behind_a_helper.txt"), in_short);
}

#[test]
fn what_is_kept_in_a_constant_first() {
    assert_apps(include_str!("cases/kept_in_a_constant.txt"), in_short);
}

macro_rules! rows {
    ($($name:ident)*) => {$(
        #[test]
        fn $name() {
            let rows = include_str!(concat!("cases/", stringify!($name), ".txt"));
            assert_code(stringify!($name), rows);
        }
    )*};
}

rows! {
    adds_of_bullmq
    workers_that_tell_jobs_apart
    workers_of_bullmq
    events_of_inngest
    functions_of_inngest
    server_of_socket_io
    starts_of_a_server
    page_of_socket_io
    connections_of_a_page
    sends_of_supabase
    listeners_of_supabase
    services_of_nest
    processors_of_nest
    modules_of_nest
    server_in_python
    server_in_flask
    client_in_python
    starts_of_a_server_in_python
}

#[test]
fn names_in_other_files() {
    let rows = include_str!("cases/names_in_other_files.txt");
    assert_beside("names_in_other_files", rows, false);
}

#[test]
fn channels_in_other_files() {
    let rows = include_str!("cases/channels_in_other_files.txt");
    assert_beside("channels_in_other_files", rows, true);
}

#[test]
fn names_through_a_helper() {
    assert_rows(include_str!("cases/names_through_a_helper.txt"), |row| {
        let (helper, rest) = row.split_once(" >> ").expect("`helper >> path: text`");
        let (path, text) = rest.split_once(": ").expect("`path: text`");
        let fill = |frame: &str| {
            let frame = frame.replace("HELPER", helper).replace("PATH", path);
            frame.replace("CODE", text)
        };
        said(&around("names_through_a_helper", fill), |files| {
            left_open(files, false)
        })
    });
}
