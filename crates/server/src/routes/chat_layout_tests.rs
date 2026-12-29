//! How the chat's context is cut into the parts of the model's request.

use super::*;
use crate::chat_cache::{Carrier, Layout};
use crate::llm::{CacheTtl, PromptCache};

const KEEP: PromptCache = PromptCache::Keep(CacheTtl::FiveMinutes);
const SYSTEM: &str = "RULES\nROW\nOWN\n";

fn cut(ends: Option<(usize, usize)>, note: Option<&str>) -> Layout {
    let ends = ends.map(|(stable, shared)| ContextEnds { stable, shared });
    layout_of(SYSTEM, ends, note)
}

#[test]
fn the_context_is_cut_where_the_app_says_and_the_note_joins_the_part_that_repeats() {
    let l = cut(Some((6, 10)), Some("Parts off."));
    assert_eq!(l.stable, "RULES\n\nParts off.\n");
    assert_eq!((l.shared.as_str(), l.own.as_str()), ("ROW\n", "OWN\n"));
}

#[test]
fn ends_that_do_not_fit_lose_no_text() {
    for ends in [None, Some((10, 6)), Some((6, 999)), Some((999, 999))] {
        let l = cut(ends, None);
        assert_eq!(l.stable, SYSTEM, "{ends:?}");
        assert!(l.shared.is_empty() && l.own.is_empty());
    }
    let l = layout_of(
        "\u{e9}t\u{e9}",
        Some(ContextEnds {
            stable: 1,
            shared: 2,
        }),
        None,
    );
    assert_eq!(l.stable, "\u{e9}t\u{e9}", "an end inside a character");
}

#[test]
fn the_api_marks_the_row_and_the_command_line_keeps_it_in_the_system_prompt() {
    let l = cut(Some((6, 10)), None);
    let api = chat_request(Carrier::Api, &l, KEEP, "Why?", false);
    assert_eq!(api.system.as_deref(), Some("RULES\n"));
    assert_eq!(api.prompt, "ROW\nOWN\n\nUser's new message:\nWhy?");
    assert_eq!(api.cache_breakpoints, [4]);
    let cli = chat_request(Carrier::Cli, &l, KEEP, "Why?", false);
    assert_eq!(cli.system.as_deref(), Some("RULES\nROW\n"));
    assert_eq!(cli.prompt, "OWN\n\nUser's new message:\nWhy?");
    assert!(cli.cache_breakpoints.is_empty());
    // Not kept: no mark.
    let off = chat_request(Carrier::Api, &l, PromptCache::Off, "Why?", false);
    assert!(off.cache_breakpoints.is_empty());
}

/// A phase chat and any other caller that names no parts is sent as it was: its whole context as
/// the system prompt and its question as the prompt.
#[test]
fn a_caller_that_names_no_parts_is_sent_as_before() {
    for carrier in [Carrier::Api, Carrier::Cli, Carrier::Other] {
        let r = chat_request(carrier, &cut(None, None), KEEP, "Why?", false);
        assert_eq!(r.system.as_deref(), Some(SYSTEM), "{carrier:?}");
        assert_eq!(r.prompt, "Why?");
    }
}
