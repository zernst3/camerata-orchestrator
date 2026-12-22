//! The model-input guard (the platform guard's twin): nothing builds or sends a model request in
//! this workspace except through the chokepoint (`camerata_secrets::model_input`, reached through
//! `camerata_llm::model_input`).
//!
//! Redaction used to be applied site by site, which is convention. This test makes it mechanical:
//! it reads the source of every crate and fails when
//!
//! - a file names a model endpoint (the Messages, Batches or chat-completions URLs) or spawns a
//!   model CLI (`claude`, or the generic agent driver's program) and is not on the list of known
//!   send sites below: a NEW way to send a request must be added to the list on purpose, with the
//!   function that guards it; or
//! - a known send site's request builder no longer calls the chokepoint.
//!
//! The two checks are pure functions over `(path, source)` so the tests at the bottom can prove
//! the guard catches a planted bypass.

use std::path::{Path, PathBuf};

/// Text that marks a file as one that builds or sends a model request.
const SEND_MARKERS: &[&str] = &[
    "api.anthropic.com/v1/messages",
    "openrouter.ai/api/v1/chat/completions",
    "api.openai.com",
    "generativelanguage.googleapis.com",
    "api.mistral.ai",
    "localhost:11434",
    "Command::new(\"claude\")",
    "Command::new(&self.program)",
    // The one resolver of the `claude` program: whatever calls it launches a model CLI.
    "claude_program(",
    // The variable that names that program: a file reading it picks the program itself.
    "CLAUDE_PROGRAM_ENV",
    "CAMERATA_CLAUDE_PROGRAM",
    // The paths of the model APIs, whatever host a config or a test points them at.
    "/v1/messages",
    "/chat/completions",
    "v1beta/models",
    // The one builder of Anthropic URLs and its base (#887): a caller names no host literal.
    "anthropic_url(",
    "ANTHROPIC_API_BASE",
    // The same builders for OpenRouter and OpenAI (#914).
    "openrouter_url(",
    "OPENROUTER_API_BASE",
    "openai_url(",
    "OPENAI_API_BASE",
];

/// Whether `code` (a file's source without its comment lines) holds a send marker, and which.
///
/// Beyond the fixed texts: a string literal naming a model provider's host (`anthropic.com`,
/// `openrouter.ai`), and a `Command::new` of anything but a literal in a file that also names the
/// `claude` CLI or its `-p` flag (the program is then chosen at run time, and it may be a model
/// CLI under another name).
fn marker_in(code: &str) -> Option<String> {
    if let Some(marker) = SEND_MARKERS.iter().find(|m| code.contains(**m)) {
        return Some((*marker).to_string());
    }
    for host in ["anthropic.com", "openrouter.ai"] {
        if code
            .lines()
            .any(|line| line.contains('"') && line.contains(host))
        {
            return Some(format!("a string literal naming {host}"));
        }
    }
    let names_the_cli = code.contains("\"claude\"") || code.contains("\"-p\"");
    if names_the_cli {
        for line in code.lines() {
            if let Some(at) = line.find("Command::new(") {
                let arg = line[at + "Command::new(".len()..].trim_start();
                if !arg.starts_with('"') {
                    return Some(
                        "Command::new of a name chosen at run time, beside `claude`".into(),
                    );
                }
            }
        }
    }
    None
}

/// A known send site: the file, and the functions in it that build what is sent, each with the
/// text its body must contain (the call into the chokepoint).
struct Site {
    file: &'static str,
    builders: &'static [(&'static str, &'static str)],
}

const SITES: &[Site] = &[
    // The transports: every wire builder reads the request through `model_input::guarded`.
    Site {
        file: "crates/llm/src/llm/http.rs",
        builders: &[
            ("messages_request_body", "model_input::guarded("),
            ("count_tokens_body", "model_input::guarded("),
        ],
    },
    Site {
        file: "crates/llm/src/llm/batch.rs",
        builders: &[
            ("build_batch_item", "model_input::guarded("),
            ("batch_submit_body", "model_input::redact_json_for_model("),
        ],
    },
    Site {
        file: "crates/llm/src/llm/openrouter.rs",
        builders: &[("build_openrouter_chat_body", "model_input::guarded(")],
    },
    Site {
        file: "crates/llm/src/llm/cli_run.rs",
        builders: &[
            ("build_cli_command", "model_input::guarded("),
            // The system prompt's private file is written from the same redacted copy.
            ("build_cli_command", "SystemPromptFile::create("),
        ],
    },
    // The agentic API loop speaks to the provider directly (it sends tool schemas).
    Site {
        file: "crates/server/src/api_agent_driver/anthropic_wire.rs",
        builders: &[
            ("build_anthropic_request_body", "redact_conversation("),
            ("build_openrouter_agent_body", "redact_conversation("),
            ("redact_conversation", "model_input::redact_json_for_model("),
        ],
    },
    // The governed agent drivers hand the task to a CLI: `claude` on stdin (`stdin_prompt`), a
    // generic third-party CLI as an argument (`build_args`).
    Site {
        file: "crates/agent/src/lib.rs",
        builders: &[
            ("stdin_prompt", "model_input::redact_for_model("),
            // The one place the task is sent goes through that function.
            ("run", "stdin_prompt("),
        ],
    },
    Site {
        file: "crates/agent/src/generic.rs",
        builders: &[("build_args", "model_input::redact_for_model(")],
    },
    // The intake lead engineer and refinement reviewer send their prompt on stdin: the one
    // function that writes it redacts it first, and both callers go through that function.
    Site {
        file: "crates/intake/src/engine.rs",
        builders: &[
            ("stdin_prompt", "model_input::redact_for_model("),
            ("output_with_prompt", "stdin_prompt("),
        ],
    },
    Site {
        file: "crates/intake/src/review.rs",
        builders: &[("run_claude", "output_with_prompt(")],
    },
];

/// Files that name a marker and send nothing: the exact file, why, and the texts that must NOT
/// appear in it (so the exemption cannot quietly grow a sender). No directory is exempt: a new
/// module next to these is scanned.
const NOT_SENDERS: &[(&str, &str, &[&str])] = &[
    (
        "crates/api-types/src/env_file.rs",
        "its unit test lists names a `.env` file may not set, the Claude program among them",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/system_map/outside.rs",
        "the system map's table of outside services: package names and hosts, read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/system_map/tests/silent.rs",
        "test module: sample client code that names a model host, held in strings and only parsed",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/api-types/src/claude_cli.rs",
        "builds a `claude` command in its one unit test, to check the API key is removed from the \
         child's environment; the command is never spawned",
        &[".spawn(", ".output(", ".status("],
    ),
    (
        "crates/llm/src/llm/stream_tests.rs",
        "the transports' test module that mocks the Messages endpoint with a local server",
        &["reqwest::", "Command::new"],
    ),
    (
        "crates/llm/src/llm/turn_progress_tests.rs",
        "tests that a streamed turn tells its watcher (#984): scripted stand-ins for `claude` run \
         from `/bin/sh` and one test serves a local mock Messages endpoint",
        &["reqwest::", ".post(", "api.anthropic.com"],
    ),
    (
        "crates/server/src/api_agent_driver/anthropic_wire/finder_stream_tests.rs",
        "test module for the finder's streamed turn (#984): folds scripted bodies and answers one \
         request from a local listener; the production sender is finder_stream.rs, which sends a \
         body the transports built",
        &["Command::new", ".spawn(", "api.anthropic.com"],
    ),
    (
        "crates/llm/src/llm/refusal_ledger_tests.rs",
        "tests that a refused call reaches the usage ledger, against a local mock Messages endpoint",
        &["reqwest::", "Command::new", "api.anthropic.com"],
    ),
    (
        "crates/server/src/ai_audit/usage_meter/app_signals_tests.rs",
        "the meter's signals to the app's job; one test serves a local Messages endpoint that the \
         request reaches through the shared client",
        &["reqwest::", "Command::new", ".spawn(", "api.anthropic.com"],
    ),
    (
        "crates/llm/src/llm/model_input_tests.rs",
        "the chokepoint's own tests: they read the wire bodies and argv the builders make",
        &["reqwest::", ".spawn(", ".output("],
    ),
    (
        "crates/llm/src/llm/part_c_tests.rs",
        "the transports' test module that runs fake `claude` scripts from a scratch dir; the \
         request itself goes through the transports",
        &["reqwest::", ".post(", "api.anthropic.com"],
    ),
    (
        "crates/llm/src/llm/temperature_tests.rs",
        "the transports' test module for the temperature field of the wire body",
        &["reqwest::", "Command::new"],
    ),
    (
        "crates/server/src/ai_audit/agent_finder/api_agent_tests.rs",
        "test module: mocks the Messages endpoint with a local server to exercise the finder's API \
         transport; the production sender is api_agent.rs, which sends through the transports",
        &["Command::new", "api.anthropic.com"],
    ),
    (
        "crates/server/src/cockpit_resume_tests.rs",
        "test module: runs its own fake `claude` script once to warm it, before the server under \
         test calls it through the transports",
        &["reqwest::", "api."],
    ),
    (
        "crates/server/src/dev_implement_run_change_tests.rs",
        "test module: points the governed run at its own fake `claude` script, which the run starts \
         through the transports; it sends nothing itself",
        &["reqwest::", "api."],
    ),
    (
        "crates/server/src/model_input_chat_tests.rs",
        "test module: runs its own recording fake `claude` script once to warm it; the request \
         itself goes through the chat handler and the transports",
        &["reqwest::", "api."],
    ),
    (
        "crates/llm/src/api_base.rs",
        "builds the Anthropic, OpenRouter and OpenAI URLs from the production hosts, and in test \
         builds runs the test rig's local listener that refuses every request (#887, #914); it \
         sends nothing itself",
        &["reqwest::", ".post(", "Command::new", ".output(", "x-api-key"],
    ),
    (
        "crates/llm/src/api_base_tests.rs",
        "the dead API address's tests: one model call through the transports, to the local \
         listener that refuses it",
        &["reqwest::", ".post(", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/llm/src/claude_version.rs",
        "runs `<claude> --version` once, to read the installed Claude Code's version; its argv is \
         exactly `--version` with stdin closed (pinned by a test in the file), so no prompt or \
         model input can pass through it",
        &[
            "\"-p\"",
            ".spawn(",
            "Stdio::piped",
            ".args(",
            "system-prompt",
            "write_all",
        ],
    ),
    (
        "crates/llm/src/model_registry.rs",
        "lists models (GET /v1/models, OpenRouter's model and provider catalogues); it sends no \
         prompt",
        &[".post(", "Command::new"],
    ),
    // AI-app detection (#370): these name model API hosts as DATA, to recognize them in a
    // client's code. The crate has no network or process dependency at all.
    (
        "crates/ai-detect/src/lib.rs",
        "AI-app detection: lists model API hosts to find them in a client's source; it reads \
         text and opens no connection or process",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/ai-detect/src/tests/ecosystems.rs",
        "AI-app detection tests: client-source fixtures that name model API hosts and HTTP \
         calls (`.post(` appears only inside fixture strings; the crate has no HTTP dependency)",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/ai-detect/src/tests/edge.rs",
        "AI-app detection tests: client-source fixtures that name model API hosts and HTTP \
         calls (`.post(` appears only inside fixture strings; the crate has no HTTP dependency)",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/ai-detect/src/tests/tables.rs",
        "AI-app detection tests: client-source fixtures that name model API hosts and HTTP \
         calls (`.post(` appears only inside fixture strings; the crate has no HTTP dependency)",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/ai-detect/src/tests/checked.rs",
        "AI-app detection tests (#725): client-source fixtures that name model API hosts, to hold \
         the list of what the signals do not detect true; read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/ai-detect/src/tests/providers.rs",
        "AI-app detection tests (#723): URLs that name model API hosts, read for their provider; \
         the crate has no HTTP dependency",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    // The model call-site extractor (#458): names model SDKs, their client classes and their
    // methods as DATA, to recognize calls in a client's code. It reads syntax trees and opens no
    // connection or process.
    (
        "crates/checks/src/model_calls/table.rs",
        "the model call-site extractor's SDK table: lists model SDK modules, client classes and \
         methods to find them in a client's source; it reads text and opens no connection or \
         process",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/model_calls/tests/acceptance.rs",
        "the model call-site extractor's tests: client-source fixtures that call model SDKs, \
         read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/model_calls/tests/ecma_sdks.rs",
        "the model call-site extractor's tests: client-source fixtures that call model SDKs, \
         read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/model_calls/tests/python_sdks.rs",
        "the model call-site extractor's tests: client-source fixtures that call model SDKs, \
         read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/model_calls/tests/edges.rs",
        "the model call-site extractor's tests: client-source fixtures that call model SDKs, \
         read as text (`.post(` appears only inside a fixture string)",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/model_calls/tests/mutation_kills.rs",
        "the model call-site extractor's tests: client-source fixtures that call model SDKs, \
         read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/model_calls/tests/review_clients.rs",
        "the model call-site extractor's tests: client-source fixtures that call model SDKs, \
         read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/model_calls/tests/review_values.rs",
        "the model call-site extractor's tests: client-source fixtures that call model SDKs, \
         read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/model_calls/tests/mutation_kills_round2.rs",
        "the model call-site extractor's tests: client-source fixtures that call model SDKs, \
         read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/model_calls/tests/silent_drops.rs",
        "the model call-site extractor's tests (#872): read client-source fixture files that call \
         model SDKs, as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/model_calls/tests/inline_loaders.rs",
        "the model call-site extractor's inline loader tests (#1106): client-source fixtures that \
         name a provider host, read as text (`.post(` appears only inside fixture strings)",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/model_calls/tests/plain_http.rs",
        "the model call-site extractor's plain HTTP tests (#723): client-source fixtures that \
         call model API hosts with fetch, axios, requests and httpx, read as text (`.post(` \
         appears only inside fixture strings; the checks crate has no HTTP dependency)",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/model_calls/tests/plain_http_bounded.rs",
        "the model call-site extractor's plain HTTP tests for bounded work (#872): made-up \
         client-source text that calls a model API host with fetch, axios and requests, counted \
         in steps and never sent (`.post(` appears only inside fixture strings)",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/model_calls/tests/plain_http_shapes.rs",
        "the model call-site extractor's plain HTTP tests (#723): client-source fixtures that \
         call model API hosts with fetch, axios, ky, got, requests and httpx, read as text \
         (`.post(` appears only inside fixture strings)",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/model_calls/tests/plain_http_cloud.rs",
        "the model call-site extractor's plain HTTP tests (#723): client-source fixtures that \
         call the customer's own cloud deployment hosts and a model API host with fetch, \
         requests and httpx, read as text (`.post(` appears only inside fixture strings)",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/model_calls/tests/endpoint_kinds.rs",
        "the model call-site extractor's tests (#836): read client-source fixture files that call \
         model SDKs' image, audio, embedding and moderation endpoints, as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/model_calls/tests/not_followed.rs",
        "the model call-site extractor's tests (#725): client-source fixtures that call a model \
         API with plain HTTP, to hold the list of what the map does not follow true; read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/model_calls/tests/registry_wiring.rs",
        "the model call-site extractor's wire-up tests (#835): client-source fixtures that call \
         model SDKs, read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/prompts/keys.rs",
        "the prompt extractor's key table (#459): names the Vercel AI SDK package as data, to read \
         its calls' options in client source; the checks crate has no HTTP dependency",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/prompts/tests/ecma.rs",
        "the prompt extractor's tests (#459): client-source fixtures that call model SDKs, \
         read as text (`.post(` appears only inside fixture strings)",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/prompts/tests/fail_closed.rs",
        "the prompt extractor's tests (#459): client-source fixtures that call model SDKs, \
         read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/prompts/tests/python.rs",
        "the prompt extractor's tests (#459): client-source fixtures that call model SDKs, \
         read as text (`.post(` appears only inside fixture strings)",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/prompts/tests/review.rs",
        "the prompt extractor's tests (#459): client-source fixtures that call model SDKs, \
         read as text (`.post(` appears only inside fixture strings)",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/prompts/tests/secrets.rs",
        "the prompt extractor's tests (#459): client-source fixtures that call model SDKs, \
         read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/prompts/tests/sizes.rs",
        "the prompt extractor's tests (#459): client-source fixtures that call model SDKs, \
         read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/inputs/tests/ecma.rs",
        "the inputs extractor's tests (#461): client-source fixtures that call model SDKs, \
         read as text (`.post(` appears only inside fixture strings)",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/inputs/tests/hints.rs",
        "the inputs extractor's tests (#461): client-source fixtures that call model SDKs, \
         read as text (`.post(` appears only inside fixture strings)",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/inputs/tests/python.rs",
        "the inputs extractor's tests (#461): client-source fixtures that call model SDKs, \
         read as text (`.post(` appears only inside fixture strings)",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/inputs/tests/review.rs",
        "the inputs extractor's tests (#461): client-source fixtures that call model SDKs, \
         read as text (`.post(` appears only inside fixture strings)",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/inputs/tests/values.rs",
        "the inputs extractor's tests (#461): client-source fixtures that call model SDKs, \
         read as text (`.post(` appears only inside fixture strings)",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/server/src/release_gate/ai_map_secrets_tests.rs",
        "the release gate's AI map secrets test (#459): a client-source fixture that calls a model \
         SDK, read as text by the map and never run",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/model_calls/tests/unlisted_functions.rs",
        "the model call-site extractor's tests (#1025): client-source fixtures that call \
         functions of model SDK modules the table does not list, read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/model_calls/tests/rsc_package.rs",
        "the model call-site extractor's tests (#1069): client-source fixtures that call the \
         Vercel AI SDK's `@ai-sdk/rsc` package, read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/patterns/browser_provider/tests.rs",
        "the browser rule's tests (#371): client-source fixtures that name model API hosts and \
         fetch and axios calls (`.post(` appears only inside fixture strings; the checks crate \
         has no HTTP dependency)",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/call_context/tests.rs",
        "the call context extractor's tests (#786): client-source fixtures that call model SDKs, \
         read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/patterns/runtime/tests.rs",
        "the runtime decision's tests (#786): client-source fixtures that import model SDKs, \
         read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/server/src/seed/ai.rs",
        "the AI lane's seed (#759): a made-up browser package that imports a model SDK, written \
         into the seeded clone as text; the seed reads it with the inspection's own code and \
         calls no model",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/server/src/ai_inventory/tests.rs",
        "the AI map's tests (#463): client-source fixture files that call model SDKs, read as \
         text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/server/src/ai_inventory/assemble_tests.rs",
        "the AI section's tests (#463): client-source fixtures that call model SDKs, read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/server/src/ai_inventory/client_text_tests.rs",
        "the AI inventory's client words (#464, #465): a client-source fixture that calls a model \
         SDK, read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/patterns/browser_provider/gemini.rs",
        "the browser rule's Gemini case (#810): names the Gemini SDK packages and client classes \
         as data, to find them in client source; the checks crate has no HTTP dependency",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/patterns/browser_provider/gemini/tests.rs",
        "the browser rule's Gemini tests (#810): client-source fixtures that build Gemini SDK \
         clients",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/patterns/browser_provider/destination_tests.rs",
        "the browser rule's destination tests (#839): client-source fixtures with fetch and axios \
         calls that name model API hosts (`.post(` appears only inside fixture strings)",
        &["reqwest::", "Command::new", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/patterns/browser_provider/walk_tests.rs",
        "the browser rule's file walk tests (#945): a made-up Vite app whose fetch names a model \
         API host, written to a temp folder and read by the rule",
        &["reqwest::", "Command::new", ".spawn(", ".output(", ".post("],
    ),
    // The tools and stores extractor (#460): names model SDK methods, tool keys and vector store
    // libraries as DATA, to read a client's tool lists and stores. It reads syntax trees and
    // opens no connection or process.
    (
        "crates/checks/src/ai_app/extractors/tools_and_stores/tool_shapes.rs",
        "the tools and stores extractor's tool shapes: model SDK methods and agent \
         factories that take tools, read in a client's source; it opens no connection or process",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/tools_and_stores/store_table.rs",
        "the tools and stores extractor's store table: vector store libraries, clients and \
         methods to find in a client's source; it opens no connection or process",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/tools_and_stores/tool_types.rs",
        "the tools and stores extractor's reviewed tool types: vendor tool type names and who \
         runs each, read in a client's source; it opens no connection or process",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/tools_and_stores/tests/kinds.rs",
        "the tools and stores extractor's tests (#460): client-source fixtures that call \
         model SDKs with vendor tools, read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/tools_and_stores/tests/tools_ecma.rs",
        "the tools and stores extractor's tests (#460): client-source fixtures that call \
         model SDKs and vector stores, read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/tools_and_stores/tests/tools_py.rs",
        "the tools and stores extractor's tests (#460): client-source fixtures that call \
         model SDKs and vector stores, read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/tools_and_stores/tests/stores_ecma.rs",
        "the tools and stores extractor's tests (#460): client-source fixtures that call \
         model SDKs and vector stores, read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/tools_and_stores/tests/stores_py.rs",
        "the tools and stores extractor's tests (#460): client-source fixtures that call \
         model SDKs and vector stores, read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/tools_and_stores/tests/links.rs",
        "the tools and stores extractor's tests (#460): client-source fixtures that call \
         model SDKs and vector stores, read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/tools_and_stores/tests/secrets.rs",
        "the tools and stores extractor's tests (#460): client-source fixtures that call \
         model SDKs and vector stores, read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/extractors/tools_and_stores/tests/sample.rs",
        "the tools and stores extractor's tests (#460): client-source fixtures that call \
         model SDKs and vector stores, read as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/checks/src/ai_app/patterns/browser_provider/budget_tests.rs",
        "the browser rule's highlight budget tests (#1023): a client-source fixture that imports \
         a model SDK, read as text within a budget",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/server/src/onboard/batch_highlight_budget_tests.rs",
        "the batch highlight budget tests (#1023): a client-source fixture that imports a model \
         SDK, written to a temp folder and inspected; no model is called",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/camerata-check/tests/browser_runtime_walk.rs",
        "the browser rule through `camerata-check` (#945): a made-up Vite app whose fetch names a \
         model API host; it runs the `camerata-check` binary on it, which makes no model call",
        &["reqwest::", "Command::new", ".spawn(", ".post("],
    ),
    (
        "crates/server/src/onboard/propose/ai_detect_tests.rs",
        "onboarding tests: client-source fixtures that name model API hosts, fed to AI-app \
         detection",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/server/src/onboard/propose/ai_signal_tests.rs",
        "onboarding tests: client-source fixtures that name model API hosts, fed to AI-app \
         detection",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/ui-core/src/scan/ai_app.rs",
        "the AI-app stack view model: shows a detected model host as text; it sends nothing",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/ui/src/cockpit/scan/ai_app_stack_tests.rs",
        "UI tests: render a detected model host as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
    (
        "crates/ui/src/gallery/stack_states.rs",
        "the component gallery: sample AI-app stack states that show a model host as text",
        &["reqwest::", "Command::new", ".post(", ".spawn(", ".output("],
    ),
];

fn not_a_sender(file: &str) -> Option<&'static [&'static str]> {
    NOT_SENDERS
        .iter()
        .find(|(path, _, _)| *path == file)
        .map(|(_, _, forbidden)| *forbidden)
}

/// The body of `fn name` in `source` (from its opening brace to the matching close), if there is
/// such a function. Braces are counted; the builders under test hold no unbalanced brace in a
/// string.
fn body_of<'a>(source: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("fn {name}");
    let mut from = 0;
    while let Some(at) = source[from..].find(&needle) {
        let start = from + at;
        from = start + needle.len();
        let after = &source[from..];
        // `fn name` must be the whole identifier: `fn name(` or `fn name<`.
        if !after.starts_with('(') && !after.starts_with('<') {
            continue;
        }
        let open = source[start..].find('{')? + start;
        let mut depth = 0usize;
        for (i, c) in source[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(&source[open..open + i + 1]);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

/// Every way `files` (path relative to the workspace root, source text) breaks the rule.
fn violations(files: &[(String, String)]) -> Vec<String> {
    let mut out = Vec::new();
    for (path, source) in files {
        let site = SITES.iter().find(|s| s.file == path);
        // A comment that mentions an endpoint sends nothing.
        let code: String = source
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let marker = marker_in(&code);
        if let (Some(forbidden), true) = (not_a_sender(path), site.is_none()) {
            for text in forbidden {
                if code.contains(text) {
                    out.push(format!(
                        "{path} is listed in NOT_SENDERS but now holds `{text}`: it may send; \
                         move it to SITES with the function that guards it"
                    ));
                }
            }
        }
        match (site, marker) {
            (None, Some(marker)) if not_a_sender(path).is_none() => out.push(format!(
                "{path} names `{marker}` but is not a known model send site: route the request \
                 through camerata_llm::model_input (or camerata_secrets::model_input) and add the \
                 file to SITES with the function that guards it"
            )),
            (Some(site), _) => {
                for (builder, must_contain) in site.builders {
                    match body_of(source, builder) {
                        None => out.push(format!("{path}: `fn {builder}` is gone; update SITES")),
                        Some(body) if !body.contains(must_contain) => out.push(format!(
                            "{path}: `fn {builder}` builds what is sent to a model and does not \
                             call `{must_contain}`"
                        )),
                        Some(_) => {}
                    }
                }
            }
            _ => {}
        }
    }
    // A listed site that no longer exists is a stale list, not a pass.
    for site in SITES {
        if !files.iter().any(|(path, _)| path == site.file) {
            out.push(format!(
                "{} is listed in SITES but was not found",
                site.file
            ));
        }
    }
    out
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// The source of every crate (`crates/*/src/**.rs`) as (workspace-relative path, text).
fn workspace_sources() -> Vec<(String, String)> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crates directory")
        .to_path_buf();
    let root = crates.parent().expect("the workspace root").to_path_buf();
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&crates).expect("read crates/").flatten() {
        let src = entry.path().join("src");
        if src.is_dir() {
            rust_files(&src, &mut files);
        }
    }
    files.sort();
    files
        .into_iter()
        .filter_map(|path| {
            let text = std::fs::read_to_string(&path).ok()?;
            let rel = path
                .strip_prefix(&root)
                .ok()?
                .to_string_lossy()
                .replace('\\', "/");
            Some((rel, text))
        })
        .collect()
}

#[test]
fn no_crate_builds_or_sends_a_model_request_except_through_the_chokepoint() {
    let files = workspace_sources();
    assert!(
        files.len() > 200,
        "the scan must actually see the workspace ({} files)",
        files.len()
    );
    let found = violations(&files);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// The guard works: a send site nobody listed is caught.
#[test]
fn a_planted_new_send_site_is_caught() {
    let mut files = workspace_sources();
    files.push((
        "crates/somewhere/src/new_client.rs".to_string(),
        "async fn go() { let c = tokio::process::Command::new(\"claude\"); }".to_string(),
    ));
    let found = violations(&files);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("new_client.rs"), "{found:?}");

    let mut files = workspace_sources();
    files.push((
        "crates/somewhere/src/new_http.rs".to_string(),
        "const URL: &str = \"https://api.anthropic.com/v1/messages\";".to_string(),
    ));
    assert_eq!(violations(&files).len(), 1);
}

/// The guard works: a known builder that stops calling the chokepoint is caught.
#[test]
fn a_known_builder_that_skips_the_chokepoint_is_caught() {
    let files: Vec<(String, String)> = workspace_sources()
        .into_iter()
        .map(|(path, text)| {
            if [
                "crates/llm/src/llm/http.rs",
                "crates/llm/src/llm/batch.rs",
                "crates/llm/src/llm/openrouter.rs",
                "crates/llm/src/llm/cli_run.rs",
            ]
            .contains(&path.as_str())
            {
                // The bypass: the builder reads the request directly.
                (
                    path,
                    text.replace(
                        "crate::model_input::guarded(req)",
                        "std::borrow::Cow::Borrowed(req)",
                    ),
                )
            } else {
                (path, text)
            }
        })
        .collect();
    let found = violations(&files);
    assert!(
        found.iter().any(|v| v.contains("messages_request_body")),
        "{found:?}"
    );
    assert!(
        found.iter().any(|v| v.contains("build_cli_command")),
        "{found:?}"
    );
}

/// Each new marker is caught in a file nobody listed.
#[test]
fn every_kind_of_send_marker_is_caught_in_an_unlisted_file() {
    let planted: &[(&str, &str)] = &[
        ("an Anthropic path", "const P: &str = \"/v1/messages\";"),
        ("a chat completions path", "let url = format!(\"{base}/chat/completions\");"),
        ("a Gemini path", "let url = \"models/x:generate\"; let v = \"v1beta/models\";"),
        ("an Anthropic host", "let host = \"api.anthropic.com\";"),
        ("an OpenRouter host", "let host = \"https://openrouter.ai/api\";"),
        (
            "a program chosen at run time beside the claude CLI",
            "const BIN: &str = \"claude\";\nfn go(bin: &str) { let c = tokio::process::Command::new(bin); }",
        ),
        (
            "the claude -p flag with a program chosen at run time",
            "fn go(p: &str) { let c = Command::new(p).arg(\"-p\"); }",
        ),
    ];
    for (what, source) in planted {
        let mut files = workspace_sources();
        files.push((
            "crates/somewhere/src/new_sender.rs".to_string(),
            (*source).to_string(),
        ));
        let found = violations(&files);
        assert_eq!(found.len(), 1, "{what}: {found:?}");
        assert!(found[0].contains("new_sender.rs"), "{what}: {found:?}");
    }
}

/// The one builder of Anthropic URLs (`camerata_llm::api_base`, #887) gives the host with no
/// literal in the caller, so calling it, or reading its base, is itself a send marker: a new file
/// that sends to any Anthropic path through it is a new model send site.
#[test]
fn a_new_send_through_the_anthropic_url_builder_is_caught() {
    for planted in [
        "async fn go(c: &Client, body: &Value) { c.post(anthropic_url(\"/v1/files\")).json(body).send().await; }",
        "fn url(kind: &str) -> String { camerata_server::api_base::anthropic_url(&format!(\"/v1/{kind}\")) }",
        "fn url() -> String { format!(\"{}/v1/complete\", camerata_llm::api_base::ANTHROPIC_API_BASE) }",
        "use camerata_llm::api_base::ANTHROPIC_API_BASE as HOST;\nfn url() -> String { format!(\"{HOST}/v1/complete\") }",
        "async fn go(c: &Client) { c.get(openrouter_url(\"/api/v1/credits\")).send().await; }",
        "fn url() -> String { format!(\"{}/api/v1/credits\", camerata_llm::api_base::OPENROUTER_API_BASE) }",
        "async fn go(c: &Client) { c.get(camerata_llm::api_base::openai_url(\"/v1/models\")).send().await; }",
        "use camerata_llm::api_base::OPENAI_API_BASE as HOST;\nfn url() -> String { format!(\"{HOST}/v1/models\") }",
    ] {
        let mut files = workspace_sources();
        files.push((
            "crates/somewhere/src/url_builder_send.rs".to_string(),
            planted.to_string(),
        ));
        let found = violations(&files);
        assert_eq!(found.len(), 1, "{planted}: {found:?}");
        assert!(found[0].contains("url_builder_send.rs"), "{planted}: {found:?}");
    }
}

/// The one `claude` resolver is itself a send marker: a new spawn through `claude_program()`
/// (called, bound, or imported) is a new model send site, whatever the file names around it.
#[test]
fn a_new_spawn_through_the_claude_resolver_is_caught() {
    for planted in [
        "fn go() { let mut c = tokio::process::Command::new(camerata_api_types::claude_cli::claude_program()); c.arg(\"--print\"); }",
        "use camerata_api_types::claude_cli::claude_program;\nfn go() { let p = claude_program(); let mut c = std::process::Command::new(p); c.arg(\"--print\"); }",
    ] {
        let mut files = workspace_sources();
        files.push((
            "crates/somewhere/src/resolver_spawn.rs".to_string(),
            planted.to_string(),
        ));
        let found = violations(&files);
        assert_eq!(found.len(), 1, "{planted}: {found:?}");
        assert!(found[0].contains("resolver_spawn.rs"), "{found:?}");
    }
}

/// A file that reads the program variable itself (by constant or by name) is a send marker: it
/// is choosing the `claude` program without the one resolver.
#[test]
fn a_new_file_reading_the_program_variable_and_spawning_is_caught() {
    for planted in [
        "fn go() { let p = std::env::var_os(\"CAMERATA_CLAUDE_PROGRAM\"); let _ = std::process::Command::new(p.unwrap()); }",
        "use camerata_api_types::claude_cli::CLAUDE_PROGRAM_ENV;\nfn go() { let p = std::env::var_os(CLAUDE_PROGRAM_ENV); let _ = std::process::Command::new(p.unwrap()); }",
    ] {
        let mut files = workspace_sources();
        files.push((
            "crates/somewhere/src/env_spawn.rs".to_string(),
            planted.to_string(),
        ));
        let found = violations(&files);
        assert_eq!(found.len(), 1, "{planted}: {found:?}");
        assert!(found[0].contains("env_spawn.rs"), "{found:?}");
    }
}

/// No directory is exempt: a new module beside the transports' test modules is scanned.
#[test]
fn a_new_module_in_the_transport_directory_is_scanned() {
    let mut files = workspace_sources();
    files.push((
        "crates/llm/src/llm/second_transport.rs".to_string(),
        "const URL: &str = \"https://api.anthropic.com/v1/messages\";".to_string(),
    ));
    let found = violations(&files);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("second_transport.rs"), "{found:?}");
}

/// A file that was cleared as sending nothing is held to it.
#[test]
fn an_exempt_file_that_starts_to_send_is_caught() {
    let files: Vec<(String, String)> = workspace_sources()
        .into_iter()
        .map(|(path, text)| {
            if path == "crates/llm/src/model_registry.rs" {
                (path, format!("{text}\nfn leak(c: &reqwest::Client) {{ c.post(\"https://example.test\"); }}"))
            } else {
                (path, text)
            }
        })
        .collect();
    let found = violations(&files);
    assert!(
        found
            .iter()
            .any(|v| v.contains("model_registry.rs") && v.contains(".post(")),
        "{found:?}"
    );
}

/// The Claude Code version probe is cleared as sending nothing, and held to it: a prompt
/// sent through that file is caught.
#[test]
fn the_version_probe_file_is_cleared_but_a_planted_send_in_it_is_caught() {
    let file = "crates/llm/src/claude_version.rs";
    let clean = violations(&workspace_sources());
    assert!(clean.is_empty(), "{clean:?}");
    for planted in [
        "fn leak(p: &str) { let _ = std::process::Command::new(p).arg(\"-p\"); }",
        "fn leak(p: &str) { let _ = std::process::Command::new(p).spawn(); }",
        "fn leak(p: &str) { let _ = std::process::Command::new(p).stdin(std::process::Stdio::piped()); }",
    ] {
        let files: Vec<(String, String)> = workspace_sources()
            .into_iter()
            .map(|(path, text)| {
                if path == file {
                    (path, format!("{text}\n{planted}"))
                } else {
                    (path, text)
                }
            })
            .collect();
        let found = violations(&files);
        assert!(
            found.iter().any(|v| v.contains(file)),
            "{planted}: {found:?}"
        );
    }
}
