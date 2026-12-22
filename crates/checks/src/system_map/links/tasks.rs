//! Jobs and messages of the systems that run work behind the app: Inngest, BullMQ, Trigger.dev and
//! timers in the code.

use camerata_api_types::system_map::{LinkKind, NotDeterminedReason, PartKind};

use super::scan::{Scan, Task, What};
use crate::client_server::syntax::{At, Value};

const INNGEST: &str = "Inngest";
const BULLMQ: &str = "BullMQ";
const TRIGGER: &str = "Trigger.dev";

/// Packages that run a function at set times: `cron.schedule("0 * * * *", sweep)`.
const TIMERS: &[&str] = &["node-cron", "cron", "croner", "node-schedule"];

/// Whether `at` is a call of one of these systems.
pub(super) fn call(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    let code = scan.code;
    let Some(function) = code.child(at, "function") else {
        return false;
    };
    let Some(origin) = code.origin(function) else {
        return false;
    };
    let method = code.method(at).map(|(_, name)| name);
    let arguments = code.arguments(at);
    let name = method.or_else(|| origin.direct.as_ref().and_then(|p| p.last().copied()));
    match (origin.specifier, name) {
        ("inngest", Some("createFunction")) => {
            let Some(settings) = arguments.first().copied() else {
                return true;
            };
            scan.out.companies.insert(INNGEST);
            let id = code.field(settings, "id");
            task(scan, at, id, INNGEST, false);
            let own = code.field(settings, "triggers");
            for trigger in own.into_iter().chain(arguments.get(1).copied()) {
                let one = match code.program.value(trigger) {
                    Value::Code(list) if code.kind(list) == "array" => code.children(list),
                    _ => vec![trigger],
                };
                for trigger in one {
                    if let Some(event) = code.field(trigger, "event") {
                        message(scan, at, LinkKind::Handles, INNGEST, event);
                    }
                }
            }
            true
        }
        ("inngest", Some("send" | "sendEvent")) => {
            scan.out.companies.insert(INNGEST);
            let sent = arguments.get(usize::from(name == Some("sendEvent")));
            let all = match sent.map(|s| (code.program.value(*s), *s)) {
                Some((Value::Code(list), _)) if code.kind(list) == "array" => code.children(list),
                Some((_, one)) => vec![one],
                None => Vec::new(),
            };
            for one in all {
                match code.field(one, "name") {
                    Some(event) => message(scan, at, LinkKind::Sends, INNGEST, event),
                    None => no_name(scan, at, LinkKind::Sends, PartKind::Message, INNGEST),
                }
            }
            true
        }
        ("inngest", _) => {
            scan.out.companies.insert(INNGEST);
            true
        }
        ("bullmq", Some("add" | "addBulk" | "upsertJobScheduler")) => {
            // The queue is the one the object was made for: `new Queue("emails")`.
            let object = code.method(at).map(|(object, _)| object);
            let queue = object.and_then(|o| match code.program.value(o) {
                Value::Code(made) if code.kind(made) == "new_expression" => {
                    code.arguments(made).first().copied()
                }
                _ => None,
            });
            match queue {
                Some(queue) => message(scan, at, LinkKind::Sends, BULLMQ, queue),
                None => no_name(scan, at, LinkKind::Sends, PartKind::Message, BULLMQ),
            }
            true
        }
        (package, Some("task" | "schedules")) if package.starts_with("@trigger.dev/") => {
            scan.out.companies.insert(TRIGGER);
            let id = arguments.first().and_then(|s| code.field(*s, "id"));
            task(scan, at, id, TRIGGER, false);
            true
        }
        (package, name) if package.starts_with("@trigger.dev/") => {
            scan.out.companies.insert(TRIGGER);
            // `hello.trigger({ id })` starts a job, and which one is not followed.
            if let Some("trigger" | "triggerAndWait" | "batchTrigger" | "batchTriggerAndWait") =
                name
            {
                let reason = NotDeterminedReason::ActionNotShown;
                let step = super::steps::name_of(code, function, 0);
                scan.not_shown(at, LinkKind::Calls, reason, PartKind::Job, Some(step));
            }
            true
        }
        (package, Some("schedule" | "scheduleJob" | "Cron")) if TIMERS.contains(&package) => {
            task(
                scan,
                at,
                arguments.first().copied(),
                "Timer in the code",
                true,
            );
            true
        }
        _ => false,
    }
}

/// `new Worker("emails", handler)` and `new CronJob("0 * * * *", sweep)`.
pub(super) fn made(scan: &mut Scan<'_, '_, '_>, at: At) {
    let code = scan.code;
    let class = code.child(at, "constructor").and_then(|c| code.origin(c));
    let Some(class) = class else { return };
    let name = class.direct.and_then(|p| p.last().copied());
    let first = code.arguments(at).first().copied();
    match (class.specifier, name) {
        ("bullmq", Some("Worker")) => {
            task(scan, at, first, BULLMQ, false);
            if let Some(queue) = first {
                message(scan, at, LinkKind::Handles, BULLMQ, queue);
            }
        }
        (package, Some("CronJob" | "Cron")) if TIMERS.contains(&package) => {
            task(scan, at, first, "Timer in the code", true);
        }
        _ => {}
    }
}

fn task(
    scan: &mut Scan<'_, '_, '_>,
    at: At,
    name: Option<At>,
    system: &'static str,
    by_file: bool,
) {
    let name = name.and_then(|n| scan.code.texts(n).into_iter().next());
    scan.out.tasks.push(Task {
        call: at.node,
        system,
        name: name.and_then(super::code::Shown::whole),
        by_file,
    });
}

fn message(scan: &mut Scan<'_, '_, '_>, at: At, link: LinkKind, system: &'static str, name: At) {
    for shown in scan.code.texts(name) {
        match shown.whole() {
            Some(name) => scan.uses(at, link.clone(), What::Message { system, name }),
            None => no_name(scan, at, link.clone(), PartKind::Message, system),
        }
    }
}

fn no_name(
    scan: &mut Scan<'_, '_, '_>,
    at: At,
    link: LinkKind,
    kind: PartKind,
    system: &'static str,
) {
    let reason = NotDeterminedReason::NameBuiltAtRunTime;
    scan.not_shown(at, link, reason, kind, Some(system.to_string()));
}
