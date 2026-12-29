//! What sending and receiving by a name look like. **To add a library, add a line to [`TABLE`].**
//!
//! `{NAME}` stands for a text in quotes or backticks or a constant (`EVENTS.PAID`), `{TEXT}` for a
//! text alone. Use `{TEXT}` where a variable at that place would say nothing. White space in the
//! code may be anything, so write `\s*` where a formatter may break the line.

use std::sync::OnceLock;

use regex::{Captures, Regex};

use super::{Kind, Side};

const TEXT: &str =
    r#"(?:"(?P<double>[^"\n]{1,200})"|'(?P<single>[^'\n]{1,200})'|`(?P<template>[^`]{1,200})`)"#;
const CONSTANT: &str = r"(?P<constant>[A-Za-z_$][\w$]*(?:\.[A-Za-z_$][\w$]*)*)";
/// The other keys of an object before the one that matters.
const KEYS: &str = r"[^{}]{0,200}?\b";

use Kind::{Address, Event, Job, Queue};
use Side::{Receives, Sends};

/// Library, what the name names, side, what it looks like.
pub const TABLE: &[(&str, Kind, Side, &str)] = &[
    (
        "inngest",
        Event,
        Sends,
        r"\.(?:send|sendEvent)\(\s*(?:[^(){},]{1,80},\s*)?\[?\s*\{{KEYS}name:\s*{NAME}",
    ),
    (
        "inngest",
        Event,
        Receives,
        r"createFunction\([\s\S]{0,300}?\bevent:\s*{NAME}",
    ),
    (
        "inngest",
        Event,
        Receives,
        r"waitForEvent\([\s\S]{0,120}?\bevent:\s*{NAME}",
    ),
    (
        "socket.io, event emitters",
        Event,
        Sends,
        r"\.emit(?:Async)?\(\s*{NAME}",
    ),
    (
        "socket.io, event emitters",
        Event,
        Receives,
        r"\.(?:on|once|addListener)\(\s*{NAME}",
    ),
    (
        "nest",
        Event,
        Receives,
        r"@(?:OnEvent|SubscribeMessage|EventPattern|MessagePattern)\(\s*{NAME}",
    ),
    (
        "supabase realtime",
        Event,
        Sends,
        r#"type:\s*["']broadcast["'],{KEYS}event:\s*{NAME}"#,
    ),
    (
        "supabase realtime",
        Event,
        Receives,
        r#"\.on\(\s*["']broadcast["'],\s*\{{KEYS}event:\s*{NAME}"#,
    ),
    (
        "publish and subscribe",
        Event,
        Sends,
        r"\.publish\(\s*{NAME}",
    ),
    (
        "publish and subscribe",
        Event,
        Receives,
        r"\.p?subscribe\(\s*{NAME}",
    ),
    ("kafka", Event, Sends, r"\.send\(\s*\{{KEYS}topic:\s*{NAME}"),
    (
        "kafka",
        Event,
        Receives,
        r"\.subscribe\(\s*\{{KEYS}topics?:\s*\[?\s*{NAME}",
    ),
    ("eventbridge", Event, Sends, r"\bDetailType:\s*{NAME}"),
    (
        "eventbridge",
        Event,
        Receives,
        r#"["']?detail-?[tT]ype["']?:\s*\[\s*{TEXT}"#,
    ),
    (
        "bullmq",
        Queue,
        Sends,
        r"new\s+Queue(?:<[^>]{0,80}>)?\(\s*{NAME}",
    ),
    (
        "bullmq",
        Queue,
        Receives,
        r"new\s+Worker(?:<[^>]{0,80}>)?\(\s*{NAME}",
    ),
    ("nest", Queue, Sends, r"@InjectQueue\(\s*{NAME}"),
    ("nest", Queue, Receives, r"@Processor\(\s*{NAME}"),
    ("bullmq", Job, Sends, r"[qQ]ueue\w*\.add\(\s*{NAME}"),
    ("bullmq", Job, Receives, r"\bjob\.name\s*===?\s*{NAME}"),
    (
        "pg-boss",
        Job,
        Sends,
        r"\bboss\.(?:send|sendAfter|publish|schedule|insert)\(\s*{NAME}",
    ),
    (
        "pg-boss",
        Job,
        Receives,
        r"\bboss\.(?:work|subscribe)\(\s*{NAME}",
    ),
    (
        "agenda",
        Job,
        Sends,
        r"\bagenda\.(?:now|every|schedule)\([\s\S]{0,60}?{TEXT}",
    ),
    ("agenda", Job, Receives, r"\bagenda\.define\(\s*{NAME}"),
    (
        "trigger.dev",
        Job,
        Sends,
        r"\btasks\.(?:trigger|batchTrigger|triggerAndWait)(?:<[^>]{0,80}>)?\(\s*{NAME}",
    ),
    (
        "trigger.dev",
        Job,
        Receives,
        r"\b(?:task|schemaTask|defineJob)\(\s*\{{KEYS}id:\s*{NAME}",
    ),
    (
        "supabase queues",
        Queue,
        Sends,
        r#"\bpgmq\.send\(\s*{TEXT}|["']send["'],\s*\{{KEYS}queue_name:\s*{NAME}"#,
    ),
    (
        "supabase queues",
        Queue,
        Receives,
        r#"\bpgmq\.(?:read|pop)\(\s*{TEXT}|["'](?:read|pop)["'],\s*\{{KEYS}queue_name:\s*{NAME}"#,
    ),
    (
        "sqs",
        Queue,
        Sends,
        r"SendMessage(?:Batch)?Command\(\s*\{{KEYS}QueueUrl:\s*{NAME}",
    ),
    (
        "sqs",
        Queue,
        Receives,
        r"ReceiveMessageCommand\(\s*\{{KEYS}QueueUrl:\s*{NAME}",
    ),
    ("celery", Job, Sends, r"\bsend_task\(\s*{NAME}"),
    (
        "celery",
        Job,
        Receives,
        r"@(?:shared_task|\w+\.task)\(\s*name\s*=\s*{TEXT}",
    ),
    ("calls", Address, Sends, r"\bfetch\(\s*{NAME}"),
    (
        "calls",
        Address,
        Sends,
        r"\b(?:axios|http|https|httpx|requests|ky|got|api|client|\w*Client|\w*Api)\.(?:get|post|put|patch|delete|request)(?:<[^>]{0,80}>)?\(\s*{TEXT}",
    ),
    (
        "calls",
        Address,
        Sends,
        r#"\b(?:url|uri|endpoint|target|proxy_pass|proxyTo)\s*[:=]\s*{TEXT}"#,
    ),
    (
        "supabase functions",
        Address,
        Sends,
        r"\bfunctions\.invoke\(\s*{NAME}",
    ),
    ("schedules", Address, Sends, r#""path"\s*:\s*{TEXT}"#),
    (
        "schedules in SQL",
        Address,
        Sends,
        r"\bhttp_(?:post|get)\([\s\S]{0,200}?{TEXT}",
    ),
    (
        "express, fastify, hono",
        Address,
        Receives,
        r"\b(?:app|server|fastify|\w*[rR]outer|routes?)\.(?:get|post|put|patch|delete|all)\(\s*{TEXT}",
    ),
    (
        "nest",
        Address,
        Receives,
        r"@(?:Get|Post|Put|Patch|Delete|All|Controller)\(\s*{TEXT}",
    ),
    (
        "fastapi, flask",
        Address,
        Receives,
        r"@\w+\.(?:get|post|put|patch|delete|route|api_route)\(\s*{TEXT}",
    ),
];

/// One line of the table, ready to search with.
pub struct Shape {
    pub kind: Kind,
    pub side: Side,
    pub find: Regex,
}

/// The table. A line that doesn't compile is left out; the test of the table names it.
pub fn all() -> &'static [Shape] {
    static ALL: OnceLock<Vec<Shape>> = OnceLock::new();
    ALL.get_or_init(|| {
        let shapes = TABLE.iter();
        shapes
            .flat_map(|(_, kind, side, look)| compiled(*kind, *side, look))
            .collect()
    })
}

/// The lines of the table that send a message, with anything in the place of its name (`next`).
pub(super) fn open() -> &'static [Shape] {
    static ALL: OnceLock<Vec<Shape>> = OnceLock::new();
    ALL.get_or_init(|| {
        let lines = TABLE.iter().filter(|(_, kind, side, look)| {
            *side == Sends && *kind != Address && look.contains("{NAME}") && !look.contains("name:")
        });
        let shapes = lines.flat_map(|(_, kind, side, look)| {
            let parts = look.split("}|").filter(|part| part.contains("{NAME"));
            parts.map(|part| {
                let part = part
                    .replace("{NAME}", "{NAME")
                    .replace("{NAME", r"(?P<next>\S)");
                let find = Regex::new(&part.replace("{KEYS}", KEYS)).ok()?;
                Some(Shape {
                    kind: *kind,
                    side: *side,
                    find,
                })
            })
        });
        shapes.flatten().collect()
    })
}

/// `look` with its placeholders filled in. A regex has each group name once, so a line with two
/// places for a name is one shape for each.
pub(super) fn compiled(kind: Kind, side: Side, look: &str) -> Vec<Shape> {
    let parts = match look.split_once("}|") {
        Some((first, second)) => vec![format!("{first}}}"), second.to_string()],
        None => vec![look.to_string()],
    };
    let parts = parts.into_iter().map(|part| {
        part.replace("{NAME}", &format!("(?:{TEXT}|{CONSTANT})"))
            .replace("{TEXT}", TEXT)
            .replace("{KEYS}", KEYS)
    });
    parts
        .filter_map(|part| Regex::new(&part).ok())
        .map(|find| Shape { kind, side, find })
        .collect()
}

/// A name as it stands in the code.
pub enum Written<'t> {
    Text(&'t str),
    Template(&'t str),
    Constant(&'t str),
}

/// Where the name of a hit is, and how it is written.
pub fn written<'t>(hit: &Captures<'t>) -> Option<(usize, Written<'t>)> {
    if let Some(text) = hit.name("double").or_else(|| hit.name("single")) {
        return Some((text.start(), Written::Text(text.as_str())));
    }
    if let Some(text) = hit.name("template") {
        return Some((text.start(), Written::Template(text.as_str())));
    }
    let constant = hit.name("constant")?;
    Some((constant.start(), Written::Constant(constant.as_str())))
}

/// What the runtimes themselves send. Two files that both listen for `error` have nothing to do
/// with each other.
pub fn is_everyday(name: &str) -> bool {
    const EVERYDAY: &[&str] = &[
        "error",
        "close",
        "closed",
        "data",
        "end",
        "message",
        "messages",
        "connect",
        "connected",
        "connection",
        "disconnect",
        "open",
        "change",
        "click",
        "ready",
        "finish",
        "exit",
        "drain",
        "abort",
        "timeout",
        "load",
        "input",
        "submit",
        "resize",
        "scroll",
        "focus",
        "blur",
        "keydown",
        "keyup",
        "request",
        "response",
        "listening",
        "readable",
        "pause",
        "resume",
        "uncaughtException",
        "unhandledRejection",
        "SIGTERM",
        "SIGINT",
        "failed",
        "completed",
        "progress",
        "update",
        "upgrade",
        "join",
        "leave",
    ];
    EVERYDAY.contains(&name)
}
