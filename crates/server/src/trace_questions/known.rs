//! The calls whose result the code knows. A value is from the app only when it is followed to a
//! text, a number, an id made up on the spot or something that a store gives back. A call that is
//! none of these may give back anything, so it ends the way.

use std::sync::OnceLock;

use regex::Regex;

/// What a call gives back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Gives {
    /// What is stored, whatever it is asked with.
    Stored,
    /// An id, a time or a random number.
    MadeUp,
    /// Something made out of its object and of what it is handed.
    ItsParts,
    Unknown,
}

fn is_like(cell: &'static OnceLock<Option<Regex>>, look: &str, text: &str) -> bool {
    let look = cell.get_or_init(|| Regex::new(look).ok()).as_ref();
    look.is_some_and(|look| look.is_match(text))
}

const MADE_UP: &str = r"(?x)^(?:
    (?:self\.|window\.|node)?crypto\.randomUUID | randomUUID | uuid(?:\.?v[1-7]|\.uuid[14])? | uuid[14]
  | nanoid | cuid2? | ulid | ksuid | Date\.now | Math\.random | performance\.now
  | SecureRandom\.(?:uuid|hex|urlsafe_base64) | secrets\.token_(?:hex|urlsafe) | time\.time
  | datetime\.(?:utc)?now | datetime\.datetime\.(?:utc)?now | timezone\.now | Time\.(?:now|current)
  | UUID\.randomUUID | Guid\.NewGuid | Instant\.now | LocalDateTime\.now | gen_random_uuid | now
  | uuid\.New(?:String)? | time\.Now)$";

/// The names of what talks to a store: whole, or at the end of a longer name.
const STORES: &str = r"(?ix)^_?(?:\w*(?:db|database|prisma|supabase|knex|repo|repository|dao
    |collection|firestore|mongo|entitymanager|sequelize|drizzle)|pool|orm|conn|connection|cursor
    |tx|trx|sql|em|pg|mysql)$";
/// Classes that stand for no table.
const NO_TABLE: &str = r"(?i)^(?:object|array|string|number|math|json|promise|reflect|map|set|date|intl|buffer|url\w*)$|input|request|param|cookie|session|form|http|header|storage|query|context|state|cache|auth";
/// Calls that ask a store for something.
const ASKS: &str = r"(?x)^(?:[Ff]ind\w*|[Ss]elect\w*|\$?[Qq]uery\w*|[Gg]et_?[Bb]y\w*|[Bb]y_?[Ii]d\w*|from|table
    |[Ww]here|get|[Ff]irst\w*|fetch(?:row|one|all|val|_\w+)|scalars?|scalar_one\w*|execute\w*|aggregate|filter)$";
/// Calls that only narrow or order what was asked for.
const GOES_ON: &str = r"(?x)^(?:single|maybeSingle|one|all|limit|offset|range|order\w*|eq|neq|gte?|lte?|in|is
    |like|ilike|not|or|and|and[WO]\w+|match|contains|lean|exec|toArray|join|\w+Join|include|populate
    |throwOnError|orElseThrow|unwrap|one_or_none|options|group\w*|having|distinct|\$?extends|take|skip
    |sort|on|using|with\w*)$";
/// Calls that write may give back what they were handed.
const WRITES: &str = r"(?:^|_|[Aa]nd|[Oo]r)(?:[Uu]pdat|[Rr]eplac|[Cc]reat|[Ii]nsert|[Uu]psert|[Mm]odif|[Ss]av|[Bb]uild|[Mm]erg)\w*$|^(?:put|set|add|delete|remove)(?:[A-Z_]\w*)?$";
const WRITES_IN_SQL: &str = r"(?i)\b(?:insert|update|merge|upsert|replace)\b";

const FUNCTIONS: &str = r"(?x)^(?:String|Number|Boolean|BigInt|parseInt|parseFloat|str|int|float|len|bool
    |list|dict|tuple|set|encodeURI(?:Component)?|(?:path\.|posix\.|os\.path\.)?(?:join|basename|resolve|normalize)
    |JSON\.stringify|json\.dumps|format|String\.(?:format|valueOf)|sprintf|fmt\.Sprintf|Math\.\w+
    |Object\.(?:keys|values|entries|freeze|fromEntries)|Array\.from|Promise\.all|Some|Ok|asyncio\.gather)$";
const METHODS: &str = r"(?x)^(?:toString|toLowerCase|toUpperCase|trim(?:Start|End)?|slice|substr(?:ing)?|replace(?:All)?
    |split|join|concat|pad(?:Start|End)|toFixed|toISOString|at|flat|sort|reverse|keys|values|entries
    |to_string|to_owned|to_s|to_i|clone|into|as_str|lower|upper|strip|format|isoformat|rjust|ljust|zfill
    |map|forEach|filter|flatMap|find|reduce|each|collect|iter|into_iter|valueOf|unwrap|hex|str)$";

/// What the call `chain` gives back. `args` is what it is handed, as it is written.
pub(super) fn gives(chain: &str, args: &str) -> Gives {
    static MADE: OnceLock<Option<Regex>> = OnceLock::new();
    static FUNCTION: OnceLock<Option<Regex>> = OnceLock::new();
    static METHOD: OnceLock<Option<Regex>> = OnceLock::new();
    static GETTER: OnceLock<Option<Regex>> = OnceLock::new();
    if is_like(&MADE, MADE_UP, chain) {
        return Gives::MadeUp;
    }
    if asks_a_store(chain, args) {
        return Gives::Stored;
    }
    if is_like(&FUNCTION, FUNCTIONS, chain) {
        return Gives::ItsParts;
    }
    let Some((_, method)) = chain.rsplit_once('.') else {
        return Gives::Unknown;
    };
    // `row.getPath()` reads a field of the row.
    let reads_a_field =
        args.trim().is_empty() && is_like(&GETTER, r"^(?:get|is)_?[A-Z]\w*$", method);
    if reads_a_field || is_like(&METHOD, METHODS, method) {
        Gives::ItsParts
    } else {
        Gives::Unknown
    }
}

/// `db.from.select.eq.single`, `Order.objects.get`: every part belongs to a question to a store.
fn asks_a_store(chain: &str, args: &str) -> bool {
    static STORE: OnceLock<Option<Regex>> = OnceLock::new();
    static NONE: OnceLock<Option<Regex>> = OnceLock::new();
    static ASK: OnceLock<Option<Regex>> = OnceLock::new();
    static MORE: OnceLock<Option<Regex>> = OnceLock::new();
    static WRITE: OnceLock<Option<Regex>> = OnceLock::new();
    static SQL: OnceLock<Option<Regex>> = OnceLock::new();
    let mut parts: Vec<&str> = chain.split('.').collect();
    while parts.len() > 2
        && matches!(
            parts[0],
            "this" | "self" | "ctx" | "context" | "app" | "deps"
        )
    {
        parts.remove(0);
    }
    let [root, rest @ ..] = parts.as_slice() else {
        return false;
    };
    let is_store = is_like(&STORE, STORES, root);
    let is_table = root.starts_with(|c: char| c.is_uppercase())
        && !is_like(&NONE, NO_TABLE, root)
        && rest.first().is_some_and(|first| {
            *first == "objects"
                || ["find", "where", "query", "select"]
                    .iter()
                    .any(|ask| first.starts_with(ask))
        });
    let asks = |part: &&str| is_like(&ASK, ASKS, part);
    let Some(last) = rest.last() else {
        return false;
    };
    let is_raw = matches!(
        last.to_ascii_lowercase().as_str(),
        "query" | "execute" | "raw" | "$queryrawunsafe" | "queryraw"
    );
    (is_store || is_table)
        && (!is_raw || reads_a_table(args))
        && !rest.iter().any(|part| is_like(&WRITE, WRITES, part))
        && !is_like(&SQL, WRITES_IN_SQL, args)
        && (asks(last) || rest.iter().any(|p| asks(&p)) && is_like(&MORE, GOES_ON, last))
}

/// Whether a statement of SQL gives back what is stored: it names a table, and nothing is put into
/// what stands before that. `select $1 as path` gives back what it is handed.
fn reads_a_table(args: &str) -> bool {
    static FROM: OnceLock<Option<Regex>> = OnceLock::new();
    static NAME: OnceLock<Option<Regex>> = OnceLock::new();
    let from = FROM
        .get_or_init(|| Regex::new(r"(?i)\bfrom\b").ok())
        .as_ref();
    let from = from.and_then(|look| look.find(args));
    // `db.query(LAST_ORDERS, [id])`, `session.execute(select(Order))`
    let is_named = is_like(&NAME, r"^\s*(?:[A-Z][A-Z0-9_]+\b|select\()", args);
    from.map_or(is_named, |from| {
        let before = &args[..from.start()];
        before.contains(['"', '\'', '`'])
            && !["${", "$1", "%s", "+", "?", "{"]
                .iter()
                .any(|put| before.contains(put))
    })
}

/// Whether a call by this name puts what it is handed somewhere: it sends, adds, writes or starts.
pub(super) fn hands_over(name: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"(?x)^(?:send\w*|emit\w*|publish\w*|add(?:Bulk|_all|Job)?|trigger\w*|batchTrigger|enqueue\w*
        |push|delay|apply_async|schedule\w*|every|now|dispatch\w*|insert\w*|upsert\w*|update\w*|create\w*
        |bulk\w+|save\w*|set|values|merge|fetch|post|put|patch|request|invoke|execute|run|perform\w*)$";
    // Go and C# begin every name with a capital.
    let first = name.chars().next().map(|c| c.to_ascii_lowercase());
    let name: String = first.into_iter().chain(name.chars().skip(1)).collect();
    is_like(&FIND, look, &name)
}

#[cfg(test)]
mod tests {
    use super::{gives, Gives};

    #[test]
    fn only_a_store_gives_back_what_is_stored() {
        for chain in [
            "db.files.find",
            "db.from.select.eq.single",
            "prisma.order.findUnique",
            "Order.objects.get",
            "Order.findByPk",
            "this.orderRepository.findOne",
            "pool.query",
            "fileRepository.FindAsync",
            "db.FindFile",
        ] {
            assert_eq!(gives(chain, "ORDERS, id"), Gives::Stored, "{chain}");
        }
        for chain in [
            "queryParam",
            "params.fetch",
            "localStorage.getItem",
            "cookieStore.get",
            "ctx.get",
            "Request.query",
            "db.files.findOneAndUpdate",
            "db.from.insert.select.single",
            "db.rpc",
            "res.json",
            "currentPath",
            "openai.chat.completions.create",
        ] {
            assert_eq!(gives(chain, "id"), Gives::Unknown, "{chain}");
        }
        let sql = "insert into files (path) values ($1) returning path";
        assert_eq!(gives("db.query", sql), Gives::Unknown);
        for (args, wanted) in [
            (
                "'select path from files where id = $1', [id]",
                Gives::Stored,
            ),
            ("select(File).where(File.id == id)", Gives::Stored),
            ("'select $1 as path', [path]", Gives::Unknown),
            ("`select '${path}' as path from files`", Gives::Unknown),
            ("req.body.sql", Gives::Unknown),
        ] {
            assert_eq!(gives("db.query", args), wanted, "{args}");
        }
    }
}
