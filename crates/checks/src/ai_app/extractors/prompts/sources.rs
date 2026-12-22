//! Where a value comes from: the tables the trace reads a call or a name against.
//!
//! Each table names the shapes a source takes in the code. A call that matches no table is not
//! guessed at: the trace records it as not followed.

/// Names a request object is known by (`req.body`, `request.json`, `ctx.request`).
pub(crate) const REQUEST_OBJECTS: &[&str] = &["req", "request", "ctx"];

/// Fields of a request object that hold an uploaded file.
pub(crate) const UPLOAD_FIELDS: &[&str] = &["file", "files", "FILES"];

/// Type names that mark a parameter as an uploaded file or as the request itself.
pub(crate) const UPLOAD_TYPES: &[&str] = &["UploadFile", "File"];
pub(crate) const REQUEST_TYPES: &[&str] = &["Request", "NextRequest", "HttpRequest", "WebSocket"];

/// Request field names that hold the user's own message, compared lowercase with `_` and `-`
/// removed. A request value with one of these names is a user message, not just a field.
pub(crate) const USER_MESSAGE_NAMES: &[&str] = &[
    "message",
    "messages",
    "prompt",
    "question",
    "query",
    "input",
    "text",
    "content",
    "usermessage",
    "userinput",
    "userprompt",
    "chatinput",
];

/// Whether a request field name is a user message.
pub(crate) fn is_user_message(name: &str) -> bool {
    let folded: String = name
        .chars()
        .filter(|c| *c != '_' && *c != '-')
        .collect::<String>()
        .to_lowercase();
    USER_MESSAGE_NAMES.contains(&folded.as_str())
}

/// Methods that read a database row whatever object they are called on.
const STRONG_DB_METHODS: &[&str] = &[
    "findUnique",
    "findUniqueOrThrow",
    "findFirst",
    "findFirstOrThrow",
    "findMany",
    "findById",
    "findOne",
    "findAll",
    "findByPk",
    "findAndCountAll",
    "$queryRaw",
    "$queryRawUnsafe",
    "queryRaw",
    "fetchone",
    "fetchall",
    "fetchmany",
    "fetch_one",
    "fetch_all",
    "fetch_val",
    "fetchrow",
    "fetchval",
    "scalar_one",
    "scalar_one_or_none",
    "scalars",
    "first_or_404",
    "get_or_404",
    "find_one",
    "objects",
];

/// Methods that read a database row when the chain also names a database object.
const WEAK_DB_METHODS: &[&str] = &[
    "query",
    "select",
    "find",
    "get",
    "all",
    "first",
    "one",
    "execute",
    "filter",
    "filter_by",
    "where",
    "from",
    "aggregate",
    "raw",
    "fetch",
];

/// Words that name a database object (`db`, `prisma`, `session`, `cursor`), matched as whole
/// words of a chain segment.
const DB_WORDS: &[&str] = &[
    "db",
    "database",
    "prisma",
    "knex",
    "pool",
    "sql",
    "supabase",
    "mongo",
    "mongoose",
    "collection",
    "repository",
    "repo",
    "session",
    "cursor",
    "conn",
    "connection",
    "drizzle",
    "sequelize",
    "objects",
    "model",
    "models",
];

/// Whether a call chain reads a database row.
pub(crate) fn is_db_read(chain: &[String]) -> bool {
    let methods = chain.iter().skip(1);
    if chain
        .iter()
        .any(|s| STRONG_DB_METHODS.contains(&s.as_str()))
    {
        return true;
    }
    let weak = methods
        .clone()
        .any(|s| WEAK_DB_METHODS.contains(&s.as_str()));
    weak && chain.iter().any(|segment| {
        words(segment)
            .iter()
            .any(|w| DB_WORDS.contains(&w.as_str()))
    })
}

/// Calls that fetch content over the network, by the chain's first segment or its whole text.
const WEB_ROOTS: &[&str] = &[
    "fetch", "axios", "got", "ky", "ofetch", "$fetch", "requests", "httpx", "aiohttp", "urlopen",
    "urllib",
];

/// Whether a call chain fetches content from the web.
pub(crate) fn is_web_fetch(chain: &[String]) -> bool {
    chain
        .first()
        .is_some_and(|root| WEB_ROOTS.contains(&root.as_str()))
}

/// Calls that read a file: the name of the reading function or method.
const FILE_READS: &[&str] = &[
    "readFileSync",
    "readFile",
    "readTextFile",
    "readTextFileSync",
    "read_text",
    "read_bytes",
];

/// Whether a call chain reads a file (`open(...)` is read by the trace itself, since its
/// result is a handle that is read later).
pub(crate) fn is_file_read(chain: &[String]) -> bool {
    chain
        .last()
        .is_some_and(|last| FILE_READS.contains(&last.as_str()))
}

/// A template engine's loader: `env.get_template("x.jinja")`.
pub(crate) fn is_template_load(chain: &[String]) -> bool {
    chain
        .last()
        .is_some_and(|last| last == "get_template" || last == "getTemplate")
}

/// Whether a chain reads the environment: `process.env.X`, `import.meta.env.X`, `Bun.env.X`,
/// `Deno.env.get("X")`, `os.environ[...]`, `os.getenv(...)`.
pub(crate) fn is_env(chain: &[String]) -> bool {
    let segments: Vec<&str> = chain.iter().map(String::as_str).collect();
    matches!(
        segments.as_slice(),
        ["process", "env", ..]
            | ["import.meta", "env", ..]
            | ["Bun", "env", ..]
            | ["Deno", "env", ..]
            | ["os", "environ", ..]
            | ["os", "getenv"]
            | ["environ", ..]
            | ["getenv"]
    )
}

/// Calls whose result carries their arguments' data unchanged (`String(x)`, `str(x)`,
/// `JSON.stringify(x)`).
const CARRY_CALLS: &[&str] = &[
    "String",
    "str",
    "repr",
    "JSON.stringify",
    "json.dumps",
    "dumps",
    "encodeURIComponent",
    "Number",
    "int",
    "float",
    "dedent",
    "textwrap.dedent",
    "inspect.cleandoc",
];

/// Whether a callee's written chain carries its arguments' data.
pub(crate) fn carries_arguments(chain: &[String]) -> bool {
    CARRY_CALLS.contains(&chain.join(".").as_str())
}

/// Methods that build new text from the receiver and the arguments (`template.format(x=...)`,
/// `text.replace("{q}", q)`, `", ".join(parts)`).
const TEXT_BUILDERS: &[&str] = &[
    "format",
    "format_map",
    "replace",
    "replaceAll",
    "join",
    "concat",
    "render",
    "substitute",
    "safe_substitute",
];

pub(crate) fn builds_text(method: &str) -> bool {
    TEXT_BUILDERS.contains(&method)
}

/// The lowercase words of a name: split at `.`, `_`, `-`, spaces and lower-to-upper case
/// changes (`customerEmail` gives `customer`, `email`; `FIRST_NAME` gives `first`, `name`).
pub(crate) fn words(name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut previous_lower = false;
    for c in name.chars() {
        if !c.is_alphanumeric() {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            previous_lower = false;
            continue;
        }
        if c.is_uppercase() && previous_lower && !current.is_empty() {
            out.push(std::mem::take(&mut current));
        }
        previous_lower = c.is_lowercase() || c.is_ascii_digit();
        current.extend(c.to_lowercase());
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}
