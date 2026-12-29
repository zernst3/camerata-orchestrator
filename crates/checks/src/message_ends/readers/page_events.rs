//! Events that the code of a page sends to itself: `dispatchEvent(new CustomEvent("cart:changed",
//! { detail }))` here, `addEventListener("cart:changed", ...)` there.
//!
//! A library or another page may be the other end of any of them, so an event with one end is
//! nothing to wonder about. See [`Road::may_have_one_end`].

use std::collections::BTreeSet;

use super::{Library, Use};
use crate::client_server::syntax::{At, Value};
use crate::message_ends::code::{Code, Maker};
use crate::message_ends::fields::given::given;
use crate::message_ends::fields::taken::taken;
use crate::message_ends::fields::{Body, Fields, Given, Path, Shape, Taken};
use crate::message_ends::form::{Lists, Road, Side};
use crate::message_ends::pattern::Pattern;

const ROAD: Road = Road {
    name: "Events of the page",
    back: None,
    any_case: false,
    takes_whole_channels: false,
    names_say_enough: false,
    signs: &["dispatchEvent", "CustomEvent", "addEventListener"],
};

pub(super) const LIBRARY: Library = Library {
    read,
    settle: |_| {},
    roads: &[ROAD],
    family: "",
    follows: |_, _| Use::Harmless,
};

fn read(code: &Code<'_, '_>, lists: &mut Lists) {
    // `new CustomEvent("sync")`: this name is the app's own, whatever browsers send.
    let own = code.calls().filter(|call| is_custom(code, *call));
    let own = own.filter_map(|call| made_event(code, call));
    let own = own.flat_map(|name| code.names(name));
    let own: BTreeSet<Pattern> = own.map(|name| name.pattern).collect();
    for call in code.calls() {
        if let Some(name) = made_event(code, call) {
            let is_own = |name: &str| !is_of_the_browser(name) || is_custom(code, call);
            add(
                code,
                lists,
                (Side::Sends, call, name),
                &detail(code, call),
                is_own,
            );
        } else if let Some((object, "addEventListener")) = code.method(call) {
            listens(code, lists, call, (Some(object), &own));
        } else if is_global_listener(code, call) {
            listens(code, lists, call, (None, &own));
        }
    }
}

/// `addEventListener("cart:changed", ...)` of the window.
fn is_global_listener(code: &Code<'_, '_>, call: At) -> bool {
    let of = code.called_from(call);
    of.is_some_and(|(package, path)| package.is_empty() && path == ["addEventListener"])
}

/// The name in `new CustomEvent(name, ...)`, and in `super(name, ...)` of a class of its own.
fn made_event(code: &Code<'_, '_>, call: At) -> Option<At> {
    let program = code.program;
    let tree = &program.module(call.file)?.tree;
    let is_event = |name: &str| matches!(name, "CustomEvent" | "Event");
    if program.kind(call) == "new_expression" {
        let (package, path) = code.called_from(call)?;
        let name = match path.as_slice() {
            [name] | ["window" | "globalThis" | "self", name] => name,
            _ => return None,
        };
        return (package.is_empty() && is_event(name)).then(|| code.argument(call, 0))?;
    }
    if tree.child(call.node, "function").map(|f| tree.text(f)) != Some("super") {
        return None;
    }
    let mut node = call.node;
    while !tree.kind(node).starts_with("class") || tree.is(node, "class_body") {
        let up = tree.parent(node);
        if up == node {
            return None;
        }
        node = up;
    }
    let heritage = tree.child_of_kind(node, "class_heritage")?;
    let of = tree.text(heritage).trim_start_matches("extends").trim();
    let of = of.split(['<', ' ', '{']).next().unwrap_or(of);
    is_event(of).then(|| code.argument(call, 0))?
}

/// What the event holds. Without `detail` it holds nothing.
fn detail(code: &Code<'_, '_>, call: At) -> Body {
    let nothing = Body::Given(Given {
        values: vec![Shape::Fields(Fields::default())],
        ..Given::default()
    });
    let Some(options) = code.argument(call, 1) else {
        return nothing;
    };
    let Some(object) = code.object(options) else {
        return Body::NotShown;
    };
    match code.member_in(object, "detail") {
        Some(detail) => Body::Given(given(code, &[detail], call, None)),
        None => match code.names_of_member(object, "detail") {
            None => nothing,
            Some(_) => Body::NotShown,
        },
    }
}

fn listens(
    code: &Code<'_, '_>,
    lists: &mut Lists,
    call: At,
    (object, own): (Option<At>, &BTreeSet<Pattern>),
) {
    // `new EventSource(...)`, a socket, the player of a package: somebody else sends these.
    let is_of_others = object.is_some_and(|object| {
        let made = match code.program.value(object) {
            Value::Code(made) => code.called_from(made),
            _ => None,
        };
        let is_of_browser = |(package, path): (String, Vec<&str>)| {
            package.is_empty() && path.last().is_some_and(|name| OF_OTHERS.contains(name))
        };
        made.is_some_and(is_of_browser)
            || matches!(code.maker(object), Maker::Package(package, _) if !package.is_empty())
    });
    let Some(name) = code.argument(call, 0).filter(|_| !is_of_others) else {
        return;
    };
    let handler = code.argument(call, 1);
    let body = handler.and_then(|handler| taken(code, handler, 0));
    let body = body.map_or(Body::NotShown, |all| Body::Taken(of_detail(all)));
    let is_own = |name: &str| !is_of_the_browser(name) || own.contains(&Pattern::text(name));
    add(code, lists, (Side::Receives, call, name), &body, is_own);
}

/// What the browser itself sends events on.
const OF_OTHERS: &[&str] = &[
    "EventSource",
    "WebSocket",
    "Worker",
    "SharedWorker",
    "Audio",
];

/// The listener gets the event, and the message is its `detail`.
fn of_detail(taken: Taken) -> Taken {
    let inner = |path: &Path| match path.fields.split_first() {
        Some((first, rest)) if first == "detail" => Some(Path {
            fields: rest.to_vec(),
            ..path.clone()
        }),
        None => Some(path.clone()),
        Some(_) => None,
    };
    let reads = taken.reads.into_iter().filter_map(|read| {
        let path = inner(&read.path).filter(|_| !read.path.fields.is_empty())?;
        Some(crate::message_ends::fields::Read { path, ..read })
    });
    Taken {
        names: vec![String::new()],
        reads: reads.collect(),
        goes_on: taken.goes_on.iter().filter_map(inner).collect(),
        ..Taken::default()
    }
}

fn add(
    code: &Code<'_, '_>,
    lists: &mut Lists,
    (side, call, name): (Side, At, At),
    body: &Body,
    is_own: impl Fn(&str) -> bool,
) {
    for name in code.names(name) {
        if name.pattern.plain().is_some_and(|name| !is_own(name)) {
            continue;
        }
        let mut end = code.end(side, ROAD, &Pattern::any(), &name, call);
        end.body = body.clone();
        lists.ends.push(end);
    }
}

/// `new Event("change")` is the event of the browser, sent by hand.
fn is_custom(code: &Code<'_, '_>, call: At) -> bool {
    let of = code.called_from(call);
    of.is_none_or(|(_, path)| path.last() == Some(&"CustomEvent"))
}

/// Whether browsers send an event of this name.
pub(super) fn is_of_the_browser(name: &str) -> bool {
    NATIVE.binary_search(&name).is_ok()
}

/// In the order of the letters.
const NATIVE: &[&str] = &[
    "DOMAttrModified",
    "DOMCharacterDataModified",
    "DOMContentLoaded",
    "DOMFocusIn",
    "DOMFocusOut",
    "DOMMouseScroll",
    "DOMNodeInserted",
    "DOMNodeRemoved",
    "DOMSubtreeModified",
    "MSFullscreenChange",
    "abort",
    "activate",
    "addsourcebuffer",
    "addstream",
    "addtrack",
    "afterprint",
    "animationcancel",
    "animationend",
    "animationiteration",
    "animationstart",
    "appinstalled",
    "audioend",
    "audioprocess",
    "audiostart",
    "auxclick",
    "availablechange",
    "backgroundfetchsuccess",
    "beforeinput",
    "beforeinstallprompt",
    "beforematch",
    "beforeprint",
    "beforetoggle",
    "beforeunload",
    "beforexrselect",
    "blocked",
    "blur",
    "boundary",
    "bufferedamountlow",
    "cached",
    "cancel",
    "canplay",
    "canplaythrough",
    "change",
    "chargingchange",
    "checking",
    "click",
    "close",
    "closing",
    "complete",
    "compositionend",
    "compositionstart",
    "compositionupdate",
    "connect",
    "connectionstatechange",
    "contentvisibilityautostatechange",
    "contextmenu",
    "controllerchange",
    "copy",
    "cuechange",
    "currententrychange",
    "cut",
    "dataavailable",
    "datachannel",
    "dblclick",
    "devicechange",
    "devicelightlevel",
    "devicemotion",
    "deviceorientation",
    "deviceorientationabsolute",
    "deviceproximity",
    "disconnect",
    "dispose",
    "downloading",
    "drag",
    "dragend",
    "dragenter",
    "dragleave",
    "dragover",
    "dragstart",
    "drop",
    "durationchange",
    "emptied",
    "encrypted",
    "end",
    "ended",
    "enter",
    "enterpictureinpicture",
    "error",
    "exit",
    "fail",
    "fetch",
    "finish",
    "focus",
    "focusin",
    "focusout",
    "formdata",
    "freeze",
    "fullscreenchange",
    "fullscreenerror",
    "gamepadconnected",
    "gamepaddisconnected",
    "gesturechange",
    "gestureend",
    "gesturestart",
    "gotpointercapture",
    "hashchange",
    "icecandidate",
    "iceconnectionstatechange",
    "icegatheringstatechange",
    "input",
    "inputsourceschange",
    "install",
    "interest",
    "invalid",
    "keydown",
    "keypress",
    "keystatuseschange",
    "keyup",
    "languagechange",
    "leave",
    "leavepictureinpicture",
    "levelchange",
    "load",
    "loadeddata",
    "loadedmetadata",
    "loadend",
    "loading",
    "loadingdone",
    "loadingerror",
    "loadstart",
    "loseinterest",
    "lostpointercapture",
    "managedconfigurationchange",
    "mark",
    "message",
    "messageerror",
    "mousedown",
    "mouseenter",
    "mouseleave",
    "mousemove",
    "mouseout",
    "mouseover",
    "mouseup",
    "mousewheel",
    "mozfullscreenchange",
    "msvisibilitychange",
    "navigate",
    "navigateerror",
    "navigatesuccess",
    "negotiationneeded",
    "nomatch",
    "notificationclick",
    "notificationclose",
    "noupdate",
    "obsolete",
    "offline",
    "online",
    "onwheel",
    "open",
    "orientationchange",
    "pagehide",
    "pagereveal",
    "pageshow",
    "pageswap",
    "paste",
    "pause",
    "paymentmethodchange",
    "periodicsync",
    "play",
    "playing",
    "pointercancel",
    "pointerdown",
    "pointerenter",
    "pointerleave",
    "pointerlockchange",
    "pointerlockerror",
    "pointermove",
    "pointerout",
    "pointerover",
    "pointerrawupdate",
    "pointerup",
    "popstate",
    "prerenderingchange",
    "progress",
    "push",
    "pushstate",
    "pushsubscriptionchange",
    "ratechange",
    "readystatechange",
    "rejectionhandled",
    "removesourcebuffer",
    "removestream",
    "removetrack",
    "reset",
    "resize",
    "result",
    "resume",
    "scroll",
    "scrollend",
    "scrollsnapchange",
    "scrollsnapchanging",
    "securityfailure",
    "securitypolicyviolation",
    "seeked",
    "seeking",
    "select",
    "selectionchange",
    "selectstart",
    "shippingaddresschange",
    "show",
    "signalingstatechange",
    "slotchange",
    "soundend",
    "soundstart",
    "sourceclose",
    "sourceended",
    "sourceopen",
    "speechend",
    "speechstart",
    "squeeze",
    "stalled",
    "start",
    "statechange",
    "stop",
    "storage",
    "submit",
    "success",
    "suspend",
    "sync",
    "test",
    "test-passive",
    "textInput",
    "textupdate",
    "timeout",
    "timeupdate",
    "toggle",
    "tonechange",
    "touchcancel",
    "touchend",
    "touchforcechange",
    "touchmove",
    "touchstart",
    "track",
    "transitioncancel",
    "transitionend",
    "transitionrun",
    "transitionstart",
    "turn",
    "uncapturederror",
    "unhandledrejection",
    "unload",
    "updateend",
    "updatefound",
    "updateready",
    "updatestart",
    "upgradeneeded",
    "versionchange",
    "visibilitychange",
    "vite:preloadError",
    "voiceschanged",
    "volumechange",
    "waiting",
    "waitingforkey",
    "webglcontextlost",
    "webglcontextrestored",
    "webkitAnimationEnd",
    "webkitTransitionEnd",
    "webkitfullscreenchange",
    "webkitvisibilitychange",
    "wheel",
    "zoom",
];
