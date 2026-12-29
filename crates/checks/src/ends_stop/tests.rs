use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::Duration;

use super::{look, look_now, sign, Stop, Stopped};
use crate::arch_checker::RepoView;
use crate::client_server::syntax::in_parallel;
use crate::extract::highlight_budget::HighlightBudget;

/// Long enough for the slowest machine. Nothing waits for it when all is well.
const PATIENCE: Duration = Duration::from_secs(100);

/// What `work` gives under `stop`, or `None` when it was stopped. Another fault goes on.
fn under<T>(stop: &Stop, work: impl FnOnce() -> T) -> Option<T> {
    match catch_unwind(AssertUnwindSafe(|| stop.over(work))) {
        Ok(found) => Some(found),
        Err(why) if why.is::<Stopped>() => None,
        Err(why) => std::panic::resume_unwind(why),
    }
}

type Files = Vec<(String, String)>;
type Compare = fn(&Files);

fn view(files: &Files) -> RepoView<'_> {
    RepoView {
        spec: "acme/shop",
        files,
        highlight_budget: HighlightBudget::unhurried(),
    }
}

/// Every comparison, with reading what it holds against each other.
const EACH: [(&str, Compare); 5] = [
    ("settings", |files| {
        crate::setting_ends::in_repo(&view(files), true, true).map(|c| c.lines());
    }),
    ("schedules", |files| {
        crate::schedule_ends::in_repo(&view(files), true, true).map(|c| c.lines());
    }),
    ("AI tools", |files| {
        crate::tool_ends::compare::compare(&crate::tool_ends::tool_ends(&view(files))).lines();
    }),
    ("stored data", |files| {
        crate::stored_ends::compare::compare(&crate::stored_ends::stored_ends(&view(files)))
            .lines();
    }),
    ("messages", |files| {
        let source = crate::message_ends::Source {
            spec: "acme/shop",
            files,
            not_given: &[],
        };
        let lists = crate::message_ends::read(&[source]);
        crate::message_ends::compare(&lists).lines(&lists);
    }),
];

#[test]
fn a_look_leaves_only_once_the_sign_is_given() {
    look_now();
    let stop = Stop::default();
    let work = || (0..10_000).for_each(|_| look());
    assert_eq!(under(&stop, work), Some(()));
    let gives_it = || {
        stop.give();
        work();
    };
    assert_eq!(under(&stop, gives_it), None);
    // Work that begins after the sign does not begin at all.
    let mut has_begun = false;
    assert_eq!(under(&stop, || has_begun = true), None);
    assert!(!has_begun);
    // The thread is free again, and another sign says nothing about it.
    assert!(sign().is_none());
    work();
    assert_eq!(under(&Stop::default(), work), Some(()));
}

#[test]
fn the_threads_that_help_stop_too() {
    let stop = Stop::default();
    let items: Vec<u32> = (0..64).collect();
    let endless = |_: &u32| {
        stop.give();
        // Without the sign on this thread it would never end.
        loop {
            look();
        }
    };
    let read = || in_parallel::<u32, ()>(&items, endless);
    assert!(under(&stop, read).is_none());
}

/// Settings and schedules in many files, a queue, a store and a tool with twelve helpers in a row,
/// of which each hands its parameter on 24 times.
fn large() -> Files {
    use std::fmt::Write;
    let mut helpers = String::new();
    for at in 0..12 {
        let next = at + 1;
        let calls = format!("  h{next}(a);\n").repeat(24);
        let _ = write!(helpers, "function h{at}(a) {{\n{calls}}}\n");
    }
    let mut files = vec![
        ("package.json".to_string(), "{\"dependencies\":{\"next\":\"16\",\"bullmq\":\"5\",\"openai\":\"5\"}}\n".to_string()),
        ("vercel.json".to_string(), "{\"crons\":[{\"path\":\"/api/cron/a\",\"schedule\":\"0 3 * * *\"}]}\n".to_string()),
        (".env.example".to_string(), "SHOP_URL=\n".to_string()),
        (
            "src/tools.ts".to_string(),
            format!("import OpenAI from \"openai\";\nconst client = new OpenAI();\nconst tools = [{{ type: \"function\", function: {{ name: \"find\", parameters: {{ type: \"object\", properties: {{ id: {{ type: \"string\" }} }} }} }} }}];\nclient.chat.completions.create({{ tools }});\nexport async function answer(message) {{\n  for (const call of message.tool_calls) {{\n    const args = JSON.parse(call.function.arguments);\n    if (call.function.name === \"find\") h0(args.id);\n  }}\n}}\n{helpers}function h12(a) {{ go(a); }}\n"),
        ),
    ];
    for at in 0..40 {
        files.push((
            format!("src/a{at}.ts"),
            format!("import {{ Queue }} from \"bullmq\";\nnew Queue(\"q{at}\").add(\"n{at}\", {{ a: process.env.A{at} }});\nlocalStorage.setItem(\"k{at}\", \"1\");\n"),
        ));
    }
    files
}

#[test]
fn every_comparison_stops_at_the_sign() {
    let files = large();
    for (name, compare) in EACH {
        let stop = Stop::default();
        // The sign is there before the first look inside, and after the one at the start.
        let run = || {
            stop.give();
            compare(&files);
        };
        assert!(under(&stop, run).is_none(), "{name}");
    }
}

/// The slow sample of the second review: it takes more than a minute, and with the sign it ends
/// while it is at work.
#[test]
fn a_slow_comparison_ends_while_it_is_at_work() {
    let (stop, files) = (Stop::default(), large());
    let (tell, told) = channel::<()>();
    let of_thread = stop.clone();
    let (_, tools) = EACH[2];
    let thread = std::thread::spawn(move || {
        let _alive = tell;
        under(&of_thread, || tools(&files)).is_some()
    });
    let ended = told.recv_timeout(Duration::from_millis(500));
    assert_eq!(ended, Err(RecvTimeoutError::Timeout), "still at work");
    stop.give();
    let ended = told.recv_timeout(PATIENCE);
    assert_eq!(ended, Err(RecvTimeoutError::Disconnected), "it goes on");
    assert!(!thread.join().unwrap(), "it was stopped and not done");
}
