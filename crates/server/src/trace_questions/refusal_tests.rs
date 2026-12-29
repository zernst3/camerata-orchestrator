use super::{of, Kind, Looks, Refusal};
use crate::trace_questions::made::Call;
use crate::trace_questions::source::Source;

/// What the check on the line with `check` refuses before the line with `use(`.
fn refused(code: &str) -> Result<Refusal, &'static str> {
    let source = Source::of("a.ts", code);
    let at = |text: &str| {
        let from = code.find(text).unwrap();
        from..code[from..].find('\n').map_or(code.len(), |n| from + n)
    };
    let counts = |_: &Source, call: &Call| {
        ["isOwn", "Schema", "test", "includes", "startsWith", "own"]
            .iter()
            .any(|name| call.chain.contains(name))
            .then(Looks::default)
    };
    let throws = |chain: &str| (chain == "ownOrThrow").then(Looks::default);
    let kind = Kind {
        counts: &counts,
        throws: &throws,
        is_list: &|_, _| true,
        same: None,
    };
    of(&source, &at("/*check*/"), Some(&at("use(")), &kind)
}

fn within(lines: &str) -> String {
    format!("function f(req, path) {{\n  const KINDS = ['a'];\n  {lines}\n  use(path);\n}}\n")
}

fn about(refusal: &Refusal) -> Vec<&str> {
    refusal.about.iter().map(String::as_str).collect()
}

#[test]
fn a_refusal_leaves_the_function() {
    for lines in [
        "/*check*/ if (!isOwn(path)) return;",
        "/*check*/ if (!isOwn(path)) {\n    res.status(400);\n    return;\n  }",
        "/*check*/ if (!path || !isOwn(path)) throw new Error('no');",
        "/*check*/ const ok = await isOwn(path);\n  if (!ok) return;",
        "/*check*/ ownOrThrow(path);",
        "/*check*/ if (!KINDS.includes(path)) return;",
        "/*check*/ if (!['a', 'b'].includes(path)) return;",
        "/*check*/ if (!path.startsWith(ROOT)) return;",
        "/*check*/ if (!/^[a-z]+$/.test(path)) return;",
        "/*check*/ if (path !== 'a') return;",
    ] {
        let refusal = refused(&within(lines));
        let refusal = refusal.unwrap_or_else(|why| panic!("{lines}: {why}"));
        assert!(about(&refusal).contains(&"path"), "{lines}: {refusal:?}");
    }
    // What a schema gives back is right.
    let parsed = refused(&within(
        "/*check*/ const body = bodySchema.parse(req.body);",
    ))
    .unwrap();
    assert!(parsed.gives.is_some());
    let read =
        "/*check*/ const read = bodySchema.safeParse(req.body);\n  if (!read.success) return;";
    assert!(refused(&within(read)).unwrap().gives.is_some());
}

#[test]
fn everything_else_refuses_nothing() {
    for lines in [
        // The result is thrown away, logged or kept and never asked for.
        "/*check*/ isOwn(path);",
        "/*check*/ console.log(isOwn(path));",
        "/*check*/ const ok = isOwn(path);",
        "/*check*/ const ok = isOwn(path);\n  if (!ok) log(path);",
        "/*check*/ const ok = isOwn(path);\n  if (ok) return;",
        "/*check*/ if (!isOwn(path)) log(path);",
        // The wrong way round.
        "/*check*/ if (isOwn(path)) return;",
        "/*check*/ if (KINDS.includes(path)) return;",
        // It looks for something bad, and everything else gets through.
        "/*check*/ if (path.includes('..')) return;",
        "/*check*/ if (path.startsWith('..')) return;",
        "/*check*/ if (/\\.\\./.test(path)) return;",
        "/*check*/ if (path === 'secret') return;",
        // Everything fits, or whoever asks says what is right.
        "/*check*/ if (!/.*/.test(path)) return;",
        "/*check*/ if (!/^.*$/.test(path)) return;",
        "/*check*/ if (!path.startsWith(req.body.root)) return;",
        "/*check*/ const own = req.body.kinds;\n  if (!own.includes(path)) return;",
        // It leaves only sometimes, or somebody catches it.
        "/*check*/ if (!isOwn(path)) { if (strict) return; }",
        "/*check*/ await ownOrThrow(path).catch(log);",
        // One of the two is enough to get through.
        "/*check*/ if (!isOwn(path) && !req.isAdmin) return;",
        // Its type, its length, or whether it is there.
        "/*check*/ if (typeof path !== 'string') return;",
        "/*check*/ if (path.length > 500) return;",
        "/*check*/ if (!path) return;",
        "/*check*/ if (path === undefined) return;",
        // The list comes with the request.
        "/*check*/ if (!req.body.kinds.includes(path)) return;",
        // Leaves only the function that is written there.
        "/*check*/ if (!isOwn(path)) {\n    later(() => { return; });\n  }",
        "/*check*/ const read = bodySchema.safeParse(req.body);\n  use2(read);",
    ] {
        assert!(refused(&within(lines)).is_err(), "{lines}");
    }
}
