//! What a request asks of the prompt cache reaches the wire: marks on the API, the documented
//! settings on the command line. A request that asks nothing is sent as it always was.

use super::part_c_tests::shape_request;
use super::*;

const MODEL: &str = "claude-sonnet-5-5";

fn body(cache: PromptCache) -> serde_json::Value {
    let req = shape_request().with_prompt_cache(cache);
    messages_request_body(&req, MODEL, CacheTtl::FiveMinutes)
}

fn marks(v: &serde_json::Value) -> usize {
    v.to_string().matches("cache_control").count()
}

#[test]
fn a_kept_system_prompt_is_a_marked_block_of_its_own() {
    let kept = body(PromptCache::Keep(CacheTtl::FiveMinutes));
    let system = kept["system"].as_array().expect("a block");
    assert_eq!(system.len(), 1);
    assert_eq!(system[0]["text"], "You are an auditor.");
    assert_eq!(system[0]["cache_control"]["type"], "ephemeral");
    assert_eq!(marks(&kept["messages"]), 2, "and the caller's segments");
}

/// The transport asks for the life the request names, on every mark: entries of one request that
/// run out at different times could not be read back whole.
#[test]
fn every_mark_of_a_request_that_asks_for_an_hour_asks_for_an_hour() {
    fn lives(v: &serde_json::Value, out: &mut Vec<serde_json::Value>) {
        match v {
            serde_json::Value::Object(o) => {
                out.extend(o.get("cache_control").map(|c| c["ttl"].clone()));
                o.values().for_each(|v| lives(v, out));
            }
            serde_json::Value::Array(a) => a.iter().for_each(|v| lives(v, out)),
            _ => {}
        }
    }
    let req = shape_request().with_prompt_cache(PromptCache::Keep(CacheTtl::OneHour));
    let (body, ttl) = http::realtime_body(&req, MODEL);
    assert_eq!(ttl, CacheTtl::OneHour, "and it is priced as an hour");
    let mut all = Vec::new();
    lives(&body, &mut all);
    assert_eq!(all, vec![serde_json::json!("1h"); 3], "{body}");
}

#[test]
fn a_request_that_turns_the_cache_off_carries_no_mark() {
    let off = body(PromptCache::Off);
    assert_eq!(marks(&off), 0, "{off}");
    assert_eq!(off["system"], "You are an auditor.");
}

#[test]
fn a_request_that_asks_nothing_is_sent_as_before() {
    let plain = messages_request_body(&shape_request(), MODEL, CacheTtl::FiveMinutes);
    assert_eq!(plain, body(PromptCache::Transport));
    assert_eq!(plain["system"], "You are an auditor.");
    assert_eq!(marks(&plain["messages"]), 2);
}

/// The variables the `claude` program is started with for `cache` (`None` = taken away).
fn cli_env(cache: PromptCache) -> Vec<(String, Option<String>)> {
    let req = shape_request().with_prompt_cache(cache);
    let call = build_cli_command(&req, MODEL, "11111111-2222-4333-8444-555555555555").unwrap();
    let mut set: Vec<(String, Option<String>)> = call
        .cmd
        .as_std()
        .get_envs()
        .map(|(k, v)| {
            (
                k.to_string_lossy().into_owned(),
                v.map(|v| v.to_string_lossy().into_owned()),
            )
        })
        .filter(|(k, _)| k.contains("PROMPT_CACH"))
        .collect();
    set.sort();
    set
}

#[test]
fn the_command_line_is_told_with_its_own_settings() {
    let on = |k: &str, v: &str| (k.to_string(), Some(v.to_string()));
    let gone = |k: &str| (k.to_string(), None);
    assert!(cli_env(PromptCache::Transport).is_empty());
    assert_eq!(
        cli_env(PromptCache::Off),
        [on("DISABLE_PROMPT_CACHING", "1")]
    );
    assert_eq!(
        cli_env(PromptCache::Keep(CacheTtl::FiveMinutes)),
        [
            on("CLAUDE_CODE_PROMPT_CACHE_TTL", "5m"),
            gone("ENABLE_PROMPT_CACHING_1H"),
            on("FORCE_PROMPT_CACHING_5M", "1"),
        ]
    );
    assert_eq!(
        cli_env(PromptCache::Keep(CacheTtl::OneHour)),
        [
            on("CLAUDE_CODE_PROMPT_CACHE_TTL", "1h"),
            on("ENABLE_PROMPT_CACHING_1H", "1"),
            gone("FORCE_PROMPT_CACHING_5M"),
        ]
    );
}
