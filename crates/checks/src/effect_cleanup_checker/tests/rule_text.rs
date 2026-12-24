//! The cases the text of JAVASCRIPT-REACT-EFFECT-CLEANUP-1 names as correct or as not
//! determined, and the faults next to them.

use super::*;

/// A component with an effect, and other code of the component before it.
fn component(before: &str, body: &str, deps: &str) -> Vec<ArchViolation> {
    let src = format!(
        "import {{ useEffect, useRef, useState }} from 'react';\n\
         import {{ store, map }} from './outside';\n\
         export function Panel({{ el, api, onMove, rows }}) {{\n{before}\n\
         \x20 useEffect(() => {{\n{body}\n  }}, {deps});\n  return null;\n}}\n"
    );
    one("src/Panel.tsx", &src)
}

fn effect(body: &str) -> Vec<ArchViolation> {
    component("", body, "[]")
}

#[test]
fn a_handle_given_away_where_it_is_made_is_stopped_elsewhere() {
    for body in [
        "setSocket(new WebSocket(url));",
        "cleanups.current.push(store.subscribe(render));",
        "ref.current ??= new WebSocket(url);",
        "ref.current = { timer: setInterval(tick, 1000) };",
        "ref.current = on ? setInterval(tick, 1000) : null;",
    ] {
        assert!(effect(body).is_empty(), "{body}");
    }
}

#[test]
fn a_channel_given_away_after_it_subscribed_is_stopped_elsewhere() {
    for body in [
        "const ch = store.channel('a').on('x', render); ch.subscribe(); ref.current = ch;",
        "const ch = store.channel('a'); ch.subscribe(); setChannel(ch);",
        "const ws = new WebSocket(url); ws.addEventListener('message', render); ref.current = ws;",
        "ref.current = store.channel('a'); ref.current.subscribe();",
    ] {
        assert!(effect(body).is_empty(), "{body}");
    }
    let kept = "const ch = store.channel('a').on('x', render); ch.subscribe();";
    assert_eq!(effect(kept).len(), 1);
}

#[test]
fn work_that_another_effect_or_handler_stops_is_correct() {
    for (before, body) in [
        (
            "useEffect(() => () => window.removeEventListener('mousemove', onMove), []);",
            "window.addEventListener('mousemove', onMove);",
        ),
        (
            "const channel = useMemo(() => store.channel('a'), []);\n\
             const leave = () => { channel.unsubscribe(); };",
            "channel.subscribe();",
        ),
    ] {
        assert!(component(before, body, "[]").is_empty(), "{body}");
    }
    // It removes something else.
    let vs = component(
        "useEffect(() => () => window.removeEventListener('scroll', onScroll), []);",
        "window.addEventListener('mousemove', onMove);",
        "[]",
    );
    assert_eq!(vs.len(), 1);
}

#[test]
fn a_subscription_that_ends_by_itself_or_is_no_subscription_is_correct() {
    for body in [
        "source.pipe(take(1)).subscribe((v) => show(v));",
        "source.pipe(takeUntil(gone)).subscribe((v) => show(v));",
        "source.pipe(map(f), first()).subscribe((v) => show(v));",
        "registration.pushManager.subscribe({ userVisibleOnly: true });",
    ] {
        assert!(effect(body).is_empty(), "{body}");
    }
}

#[test]
fn a_call_named_subscribe_that_shows_no_callback_is_held_for_review() {
    let vs = effect("api.subscribe(email);");
    assert_eq!(vs.len(), 1);
    assert_eq!(vs[0].grade, ViolationGrade::Review);
}

#[test]
fn a_signal_needs_someone_who_aborts() {
    // The controller comes from elsewhere, or leaves the effect: who aborts is not seen.
    for body in [
        "window.addEventListener('x', onMove, { signal });",
        "window.addEventListener('x', onMove, { signal: ref.current.signal });",
        "const c = new AbortController(); ref.current = c; window.addEventListener('x', onMove, { signal: c.signal });",
        "window.addEventListener('x', onMove, { signal: AbortSignal.timeout(500) });",
    ] {
        assert!(effect(body).is_empty(), "{body}");
    }
    for body in [
        "const c = new AbortController(); window.addEventListener('x', onMove, { signal: c.signal });",
        "const { signal } = new AbortController(); window.addEventListener('x', onMove, { signal });",
    ] {
        let vs = effect(body);
        assert_eq!(vs.len(), 1, "{body}");
        assert_eq!(vs[0].grade, ViolationGrade::Defect, "{body}");
    }
}

#[test]
fn a_listener_on_an_object_that_may_go_with_the_component_is_held_for_review() {
    for body in [
        "el.addEventListener('scroll', onMove);",
        "ref.current.addEventListener('scroll', onMove);",
        "const node = ref.current; node.addEventListener('scroll', onMove);",
        "window.addEventListener('x', onMove, options);",
    ] {
        let vs = effect(body);
        assert_eq!(vs.len(), 1, "{body}");
        assert_eq!(vs[0].grade, ViolationGrade::Review, "{body}");
    }
}

#[test]
fn a_listener_on_an_object_that_outlives_the_component_is_a_defect() {
    for body in [
        "window.addEventListener('scroll', onMove, true);",
        "document.body.addEventListener('scroll', onMove, { passive: true });",
        "navigator.serviceWorker.addEventListener('message', onMove);",
        "addEventListener('scroll', onMove);",
        "map.addEventListener('move', onMove);",
        "const mql = window.matchMedia('(min-width: 1px)'); mql.addEventListener('change', onMove);",
    ] {
        let vs = effect(body);
        assert_eq!(vs.len(), 1, "{body}");
        assert_eq!(vs[0].grade, ViolationGrade::Defect, "{body}");
    }
}

#[test]
fn other_words_for_stop_count_as_a_stop() {
    for body in [
        "const s = store.subscribe(render); onUnload(() => s.dispose());",
        "const ws = new WebSocket(url); onUnload(() => ws.terminate());",
        "store.subscribe(render); onUnload(() => store.disconnect());",
    ] {
        assert!(effect(body).is_empty(), "{body}");
    }
}
