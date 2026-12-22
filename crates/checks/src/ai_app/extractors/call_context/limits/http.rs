//! The limits of a call over plain HTTP: the output limit in the request body, by the address
//! the request goes to, and the time limit of the HTTP library.

use tree_sitter::Node;

use super::around;
use super::clients::Repo;
use super::docs::{http_time, Unset};
use super::options::{self, is_nothing, Reader, Shown};
use super::State;
use crate::ai_app::extractors::tools_and_stores::names::{Bound, Resolved};
use crate::ai_app::extractors::tools_and_stores::syntax::Syntax;
use crate::extract::ecma_walk::descendants;
use crate::model_calls::table::SdkLang;

/// Where the body of a request to an address holds the output limit, and what the provider
/// documents when it holds none.
pub(crate) struct Body {
    pub(crate) keys: &'static [&'static [&'static str]],
    pub(crate) unset: Unset,
}

const CHAT: &[&[&str]] = &[&["max_completion_tokens"], &["max_tokens"]];
/// The keys of every request format the table knows, for an address it does not.
const ANY: &[&[&str]] = &[
    &["max_completion_tokens"],
    &["max_tokens"],
    &["max_output_tokens"],
    &["maxTokens"],
    &["generationConfig", "maxOutputTokens"],
    &["generation_config", "max_output_tokens"],
];

const REQUIRED: &str = "the provider refuses a request that sets none, and the code at the call \
                        does not show one";

/// The request format an address takes.
pub(crate) fn body_at(url: &str) -> Body {
    let body = |keys, unset| Body { keys, unset };
    if url.contains("/embeddings")
        || url.contains("/moderations")
        || url.contains("/images")
        || url.contains("/audio")
        || url.contains("embedContent")
        || url.contains("EmbedContents")
    {
        return body(&[], Unset::NotNeeded);
    }
    if url.contains("api.openai.com") && url.contains("/responses") {
        return body(&[&["max_output_tokens"]], Unset::NoLimit);
    }
    if url.contains("/chat/completions") {
        let known = url.contains("api.openai.com") || url.contains("api.mistral.ai");
        return body(
            CHAT,
            if known {
                Unset::NoLimit
            } else {
                Unset::NotRead
            },
        );
    }
    if url.contains("api.anthropic.com") && url.contains("/messages") {
        return body(&[&["max_tokens"]], Unset::Depends(REQUIRED));
    }
    let generates = url.contains(":generateContent") || url.contains(":streamGenerateContent");
    if url.contains("generativelanguage.googleapis.com") && generates {
        return body(
            &[
                &["generationConfig", "maxOutputTokens"],
                &["generation_config", "max_output_tokens"],
            ],
            Unset::NoLimit,
        );
    }
    body(ANY, Unset::NotRead)
}

/// Whether a request to an address of a model API uses no model: the list of the models or one
/// entry of it, files, stores and the threads a later run reads. An address that asks one model
/// for something names it with a colon (`/models/gemini-2.0-flash:generateContent`).
pub(crate) fn uses_no_model(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or_default();
    let lists = path
        .rfind("/models")
        .is_some_and(|at| !path[at..].contains(':'));
    let keeps = ["/v1/files", "/v1/vector_stores", "/v1/uploads"]
        .iter()
        .any(|p| path.contains(p));
    let thread = path.contains("/v1/threads") && !path.contains("/runs");
    lists || keeps || thread || path.contains("countTokens") || path.contains("count_tokens")
}

/// The libraries whose requests are read.
pub(crate) const LIBRARIES: &[&str] = &[
    "fetch", "ofetch", "axios", "ky", "got", "requests", "httpx", "aiohttp", "urllib",
];

/// One HTTP request, as the limits need it.
pub(crate) struct Request<'q, 'a, 't, 'r, S> {
    pub(crate) reader: &'q Reader<'a, 't, S>,
    pub(crate) repo: &'q Repo<'r>,
    pub(crate) call: Node<'t>,
    pub(crate) library: &'q str,
}

impl<'t, S: Syntax> Request<'_, '_, 't, '_, S> {
    /// Whether the call makes an HTTP client rather than a request.
    pub(crate) fn makes_a_client(&self) -> bool {
        matches!(
            self.reader.callee_name(self.call).as_str(),
            "extend" | "Client" | "AsyncClient" | "ClientSession" | "Session"
        ) || (self.library != "requests" && self.reader.callee_name(self.call) == "create")
    }

    /// The text of the address, through names and the parts it is built from.
    pub(crate) fn url(&self) -> String {
        let mut out = String::new();
        let from = match self.config_first() {
            Some(config) => match self.reader.key(config, "url") {
                Shown::Value(url) => Some(url),
                _ => None,
            },
            None => match self.reader.positional(self.call, 0) {
                Shown::Value(url) => Some(url),
                _ => match self.reader.keyword(self.call, "url") {
                    Shown::Value(url) if S::LANG == SdkLang::Python => Some(url),
                    _ => None,
                },
            },
        };
        if let Some(from) = from {
            self.url_text(from, 0, &mut out);
        }
        out
    }

    fn url_text(&self, node: Node<'t>, hops: usize, out: &mut String) {
        if hops > 4 {
            return;
        }
        for n in descendants(node) {
            self.reader.step(1);
            match n.kind() {
                "string" | "template_string" => out.push_str(
                    self.reader
                        .text(n)
                        .trim_matches(|c| matches!(c, '"' | '\'' | '`')),
                ),
                "identifier" => {
                    if let Resolved::One(i) = self
                        .reader
                        .names
                        .resolve(self.reader.text(n), n.start_byte())
                    {
                        if let Bound::Value(value) = self.reader.names.decl(i).bound {
                            self.url_text(value, hops + 1, out);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// axios's one-argument form: `axios({ url, data })`.
    fn config_first(&self) -> Option<Node<'t>> {
        if self.library != "axios" {
            return None;
        }
        match self.reader.positional(self.call, 0) {
            Shown::Value(first) if S::is_object(first) => Some(first),
            _ => None,
        }
    }

    /// The request's options object: JavaScript only.
    fn options(&self) -> Shown<'t> {
        if let Some(config) = self.config_first() {
            return Shown::Value(config);
        }
        let with_body = matches!(
            self.reader.callee_name(self.call).as_str(),
            "post" | "put" | "patch" | "postForm" | "putForm" | "patchForm"
        );
        let index = if self.library == "axios" && with_body {
            2
        } else {
            1
        };
        self.reader.positional(self.call, index)
    }

    /// The body as an object, through `JSON.stringify` and `json.dumps`.
    pub(crate) fn body(&self) -> Shown<'t> {
        let found = if S::LANG == SdkLang::Python {
            ["json", "data", "content"]
                .iter()
                .map(|k| self.reader.keyword(self.call, k))
                .find(|s| !matches!(s, Shown::Absent))
                .unwrap_or_else(|| self.reader.positional(self.call, 1))
        } else if self.library == "axios" && self.config_first().is_none() {
            self.reader.positional(self.call, 1)
        } else {
            let keys: &[&str] = match self.library {
                "axios" => &["data"],
                "ky" | "got" => &["json", "body"],
                _ => &["body"],
            };
            match self.options() {
                Shown::Value(options) => keys
                    .iter()
                    .map(|k| self.reader.key(options, k))
                    .find(|s| !matches!(s, Shown::Absent))
                    .unwrap_or(Shown::Absent),
                other => other,
            }
        };
        match found {
            Shown::Value(value) => Shown::Value(self.written_out(value, 0)),
            other => other,
        }
    }

    fn written_out(&self, value: Node<'t>, hops: usize) -> Node<'t> {
        let inner = S::inner(value);
        if hops > 4 {
            return inner;
        }
        if S::is_call(inner) {
            if matches!(
                self.reader.callee_name(inner).as_str(),
                "stringify" | "dumps"
            ) {
                if let Shown::Value(object) = self.reader.positional(inner, 0) {
                    return self.written_out(object, hops + 1);
                }
            }
            // `json.dumps(payload).encode()`.
            let encoded = S::callee(inner)
                .and_then(|c| S::member_parts(c, self.reader.source))
                .filter(|(_, name)| *name == "encode");
            if let Some((object, _)) = encoded {
                return self.written_out(object, hops + 1);
            }
        }
        if S::is_identifier(inner) {
            if let Resolved::One(i) = self
                .reader
                .names
                .resolve(self.reader.text(inner), inner.start_byte())
            {
                if let Bound::Value(value) = self.reader.names.decl(i).bound {
                    if S::is_call(S::inner(value)) {
                        return self.written_out(value, hops + 1);
                    }
                }
            }
        }
        inner
    }

    /// The time limit, and what holds with none.
    pub(crate) fn time(&self) -> (State, Unset) {
        let unset = http_time(self.library);
        let own = if S::LANG == SdkLang::Python {
            self.python_time()
        } else {
            self.ecma_time()
        };
        if own != State::Absent || matches!(unset, Unset::Library(_)) {
            return (own, unset);
        }
        (self.shared_time(), unset)
    }

    fn ecma_time(&self) -> State {
        let options = match self.options() {
            Shown::Value(options) => options,
            Shown::Absent => return State::Absent,
            Shown::Hidden(why) => return State::Open(why),
        };
        if !matches!(self.library, "fetch") {
            match self.reader.key(options, "timeout") {
                Shown::Value(value) => {
                    let keys = &["request", "response", "socket", "send"];
                    match super::time_state(self.reader, value, true, keys) {
                        State::Absent => {}
                        state => return state,
                    }
                }
                Shown::Hidden(why) => return State::Open(why),
                Shown::Absent => {}
            }
        }
        match self.reader.key(options, "signal") {
            Shown::Value(value) if !is_nothing(S::inner(value), self.reader.source) => {
                around::signal(self.reader, value)
            }
            Shown::Hidden(why) => State::Open(why),
            _ => State::Absent,
        }
    }

    fn python_time(&self) -> State {
        let on_the_call = match self.reader.keyword(self.call, "timeout") {
            Shown::Absent if self.library == "urllib" => self.reader.positional(self.call, 2),
            other => other,
        };
        match on_the_call {
            Shown::Value(value) => return self.python_value(value),
            Shown::Hidden(why) => return State::Open(why),
            Shown::Absent => {}
        }
        // A client or a session the request is made on.
        let base = S::callee(self.call)
            .map(S::inner)
            .and_then(|c| S::member_parts(c, self.reader.source))
            .map(|(object, _)| S::inner(object));
        let Some(base) = base.filter(|b| S::is_identifier(*b)) else {
            return State::Absent;
        };
        // A session whose making or use is not plain in the file may carry a time limit.
        let open = || {
            State::Open(
                "the session sends its requests in a way of its own, which may set a time limit"
                    .to_string(),
            )
        };
        let name = self.reader.text(base);
        let Resolved::One(index) = self.reader.names.resolve(name, base.start_byte()) else {
            return open();
        };
        let made = match &self.reader.names.decl(index).bound {
            Bound::Value(made) if S::is_call(S::inner(*made)) => S::inner(*made),
            // The library's own module: `requests.post(..)`.
            Bound::Import { module, .. } if !module.contains('.') => return State::Absent,
            _ => return open(),
        };
        // The map takes the library from the name alone. A name that holds another library's session
        // in this function says that the two disagree.
        let made_by = S::callee(made)
            .and_then(|c| S::qualified(c, self.reader.names, self.reader.source))
            .map(|(module, _)| module);
        if made_by.is_some_and(|m| m.split('.').next() != Some(self.library)) {
            return State::Open(
                "the session is one of another library than the map names".to_string(),
            );
        }
        // `session.mount(..)` can put an adapter with a time limit under every request.
        let mounted = self.reader.names.uses(index).iter().any(|u| {
            S::member_of(*u, self.reader.source)
                .is_some_and(|(member, name)| name == "mount" || options::is_written(member))
                && self.library == "requests"
        });
        if mounted {
            return open();
        }
        match self.reader.keyword(made, "timeout") {
            Shown::Value(value) => self.python_value(value),
            Shown::Hidden(why) => State::Open(why),
            Shown::Absent => State::Absent,
        }
    }

    /// The value of a `timeout` keyword. aiohttp documents that a value of its own class can hold
    /// none, and says nothing of a bare `None`.
    fn python_value(&self, value: Node<'t>) -> State {
        if self.library == "aiohttp" && is_nothing(S::inner(value), self.reader.source) {
            return State::Open(super::NOT_SAID.to_string());
        }
        super::time_state(self.reader, value, false, &[])
    }

    /// A time limit set once for every request of the library, anywhere in the repository.
    fn shared_time(&self) -> State {
        let marks: &[&str] = match self.library {
            "axios" => &["axios.defaults", "interceptors.request"],
            "urllib" => &["setdefaulttimeout"],
            _ => return State::Absent,
        };
        if self.repo.any_file_holds(marks) {
            State::Open(
                "the repository changes how every request of this library is made, which may set \
                 a time limit"
                    .to_string(),
            )
        } else {
            State::Absent
        }
    }
}
