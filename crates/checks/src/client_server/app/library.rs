//! The request libraries, as data: which argument holds the address, the options and the body.
//!
//! Read on the publishers' own pages on 2026-12-21 and 2026-12-22 (the list is in section 2.4 of
//! `docs/design/2026-12-22_client-server-contract.md`).

/// What a request gives back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Answer {
    /// A `Response`: the data comes out of `.json()`.
    Response,
    /// An object with the data under `data` (axios, SWR and Supabase functions).
    Data,
    /// The data itself.
    Parsed,
}

/// How an address joins the client's base address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Joins {
    /// One after the other with one slash between them.
    With,
    /// As a page resolves a link: an address that starts with `/` replaces the base's path.
    Resolved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Library {
    Fetch,
    Axios,
    Ky,
    Ofetch,
    Got,
    SupabaseFunctions,
}

/// One way to call a library.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Form {
    /// Where the address is: the first argument, else the `url` key of the options.
    pub(crate) address_first: bool,
    /// The argument that holds the options.
    pub(crate) options: usize,
    /// The argument that holds the body, when it has one of its own.
    pub(crate) body: Option<usize>,
    /// The method the form always sends. Without one it is the options' `method`.
    pub(crate) method: Option<&'static str>,
}

const VERBS: &[(&str, &str)] = &[
    ("get", "GET"),
    ("post", "POST"),
    ("put", "PUT"),
    ("patch", "PATCH"),
    ("delete", "DELETE"),
    ("head", "HEAD"),
    ("options", "OPTIONS"),
];

fn verb(member: &str) -> Option<&'static str> {
    VERBS
        .iter()
        .find(|(name, _)| *name == member)
        .map(|(_, method)| *method)
}

impl Library {
    /// The library an import gives, when it is one.
    pub(crate) fn of(specifier: &str, members: &[&str]) -> Option<(Library, Option<&'static str>)> {
        // `fetch` under its own name, from a package that gives the same function.
        let fetches = matches!(
            specifier,
            "node-fetch"
                | "cross-fetch"
                | "isomorphic-fetch"
                | "undici"
                | "expo/fetch"
                | "@tauri-apps/plugin-http"
        );
        if fetches {
            return matches!(members, [] | ["fetch"]).then_some((Library::Fetch, None));
        }
        let library = match specifier {
            "axios" => Library::Axios,
            "ky" | "ky-universal" => Library::Ky,
            "ofetch" => Library::Ofetch,
            "got" => Library::Got,
            _ => return None,
        };
        match members {
            [] => Some((library, None)),
            // Named exports that are the client itself.
            ["axios"] if library == Library::Axios => Some((library, None)),
            ["ofetch" | "$fetch"] if library == Library::Ofetch => Some((library, None)),
            ["got"] if library == Library::Got => Some((library, None)),
            _ => None,
        }
    }

    /// The member of a client under its own name, when a call of it is a request.
    pub(crate) fn sends_with(self, member: &str) -> Option<&'static str> {
        let own = VERBS.iter().map(|(name, _)| *name);
        let known = own.chain(["request", "postForm", "putForm", "patchForm"]);
        known
            .filter(|name| self.form(Some(name)).is_some())
            .find(|name| *name == member)
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Library::Fetch => "fetch",
            Library::Axios => "axios",
            Library::Ky => "ky",
            Library::Ofetch => "ofetch",
            Library::Got => "got",
            Library::SupabaseFunctions => "supabase functions",
        }
    }

    /// The form of a call on the library or an instance of it: `api(...)` with no member,
    /// `api.post(...)` with one.
    pub(crate) fn form(self, member: Option<&str>) -> Option<Form> {
        let with_options = |method| Form {
            address_first: true,
            options: 1,
            body: None,
            method,
        };
        match (self, member) {
            (_, None) => Some(with_options(None)),
            (Library::Axios, Some("request")) => Some(Form {
                address_first: false,
                options: 0,
                body: None,
                method: None,
            }),
            (Library::Axios, Some(member)) => {
                let (method, has_body) = match member {
                    "postForm" => ("POST", true),
                    "putForm" => ("PUT", true),
                    "patchForm" => ("PATCH", true),
                    _ => {
                        let method = verb(member)?;
                        (method, matches!(method, "POST" | "PUT" | "PATCH"))
                    }
                };
                Some(Form {
                    address_first: true,
                    options: if has_body { 2 } else { 1 },
                    body: has_body.then_some(1),
                    method: Some(method),
                })
            }
            (Library::Ky | Library::Got, Some(member)) => {
                verb(member).map(|m| with_options(Some(m)))
            }
            (Library::Ofetch, Some("raw" | "native")) => Some(with_options(None)),
            _ => None,
        }
    }

    /// The members that make an instance with its own base address.
    pub(crate) fn makes_instance(self, member: &str) -> bool {
        match self {
            Library::Axios | Library::Ofetch => member == "create",
            Library::Ky => matches!(member, "create" | "extend"),
            Library::Got => member == "extend",
            Library::Fetch | Library::SupabaseFunctions => false,
        }
    }

    /// Members that change nothing about a client and nothing about what they get. A member that
    /// is not known may.
    pub(crate) fn only_helps(self, member: &str) -> bool {
        match self {
            Library::Axios => matches!(
                member,
                "getUri"
                    | "isAxiosError"
                    | "isCancel"
                    | "formToJSON"
                    | "AxiosError"
                    | "AxiosHeaders"
                    | "CanceledError"
                    | "Cancel"
                    | "CancelToken"
                    | "HttpStatusCode"
                    | "VERSION"
            ),
            Library::Ky => matches!(
                member,
                "stop" | "retry" | "isHTTPError" | "isTimeoutError" | "isKyError"
            ),
            Library::Got => matches!(member, "stream" | "paginate"),
            Library::Ofetch | Library::Fetch | Library::SupabaseFunctions => false,
        }
    }

    /// The options that hold the base address, and how it joins the address.
    pub(crate) fn bases(self) -> &'static [(&'static str, Joins)] {
        match self {
            Library::Axios | Library::Ofetch => &[("baseURL", Joins::With)],
            Library::Ky => &[
                ("prefixUrl", Joins::With),
                ("prefix", Joins::With),
                ("baseUrl", Joins::Resolved),
            ],
            Library::Got => &[("prefixUrl", Joins::With)],
            Library::Fetch | Library::SupabaseFunctions => &[],
        }
    }

    /// The options that hold the body.
    pub(crate) fn body_keys(self) -> &'static [&'static str] {
        match self {
            Library::Axios => &["data"],
            Library::Ky => &["json", "body"],
            Library::Got => &["json", "form", "body"],
            _ => &["body"],
        }
    }

    /// The options that hold the query.
    pub(crate) fn query_keys(self) -> &'static [&'static str] {
        match self {
            Library::Axios => &["params"],
            Library::Ky | Library::Got => &["searchParams"],
            Library::Ofetch => &["query", "params"],
            Library::Fetch | Library::SupabaseFunctions => &[],
        }
    }

    pub(crate) fn answer(self, member: Option<&str>) -> Answer {
        match self {
            Library::Fetch | Library::Ky | Library::Got => Answer::Response,
            Library::Axios | Library::SupabaseFunctions => Answer::Data,
            Library::Ofetch if member == Some("raw") => Answer::Data,
            Library::Ofetch => Answer::Parsed,
        }
    }

    /// The method when the call names none.
    pub(crate) fn default_method(self) -> &'static str {
        match self {
            Library::SupabaseFunctions => "POST",
            _ => "GET",
        }
    }
}
