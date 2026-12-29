use super::Source;

const TS: &str = "// send(req.body)
export const finish = async ({ id }: Input, note = 'x'): Promise<void> => {
  /* a check */ const row = await db.files.find(id);
  if (row) {
    log(`a ${row.name} b`, \"it's\");
  } else {
    await bus.send({
      name: 'file/uploaded',
      data: { path: row.path },
    });
  }
};
const all = rows.map((row) => row.path);
function wipe<T>(path: string) { return path; }
class A { async run(job: Job): Promise<void> { return job; } }
";

fn at(source: &Source, text: &str) -> usize {
    source.code.find(text).expect(text)
}

#[test]
fn comments_and_texts_go_and_every_byte_stays_in_its_place() {
    let source = Source::of("a.ts", TS);
    assert_eq!((source.code.len(), source.bare.len()), (TS.len(), TS.len()));
    assert!(!source.code.contains("send(req.body)") && !source.code.contains("a check"));
    assert!(source.code.contains("'file/uploaded'") && !source.bare.contains("file/uploaded"));
    // What a template puts in is code.
    assert!(source.bare.contains("row.name"));
    let python =
        "def a(path):\n    \"\"\"ensure(path) is called\"\"\"\n    x = '''no'''\n    # b\n";
    let source = Source::of("a.py", python);
    assert!(!source.code.contains("ensure") && source.code.contains("no"));
    assert!(!source.code.contains("# b"));
}

#[test]
fn functions_have_their_names_and_parameters() {
    let source = Source::of("a.ts", TS);
    let around = |text: &str| {
        let all = source.around(at(&source, text));
        let all = all.iter().map(|f| {
            let name = f.name.clone().or(f.handed_to.clone()).unwrap_or_default();
            format!("{name}({})", f.params.join(" "))
        });
        all.collect::<Vec<_>>()
    };
    assert_eq!(around("name: 'file"), ["finish(id note)"]);
    assert_eq!(around("row.path);"), ["rows.map(row)"]);
    assert_eq!(around("return path"), ["wipe(path)"]);
    assert_eq!(around("return job"), ["run(job)"]);
    let python = "def a(path, n=1):\n    if n:\n        send(path)\n\ndef b():\n    c()\n";
    let source = Source::of("a.py", python);
    let of = source.around(at(&source, "send"));
    assert_eq!(
        (of.len(), of[0].params.join(" ")),
        (1, "path n".to_string())
    );
}

#[test]
fn a_statement_is_the_whole_call_and_ends_with_its_block() {
    let source = Source::of("a.ts", TS);
    let whole = source.statement(at(&source, "row.path }"));
    let whole = &source.code[whole];
    assert!(
        whole.trim().starts_with("await bus.send({") && whole.ends_with("})"),
        "{whole}"
    );
    let chain =
        "const x = 1;\ndb\n  .from('orders')\n  .insert({\n    a,\n  })\n  .select();\nlog();\n";
    let source = Source::of("a.ts", chain);
    let whole = source.statement(at(&source, "'orders'"));
    assert_eq!(source.code[whole].trim(), &chain[13..chain.len() - 9]);
}

#[test]
fn comments_go_in_every_form_and_code_stays() {
    let text = "// all\na(); // tail\n/* one\nchecked(x)\n*/ b();\nfetch(\"http://x/y\");\n\
                glob('src/**/*.ts');\n/** doc */ c();\nd(); /* two\nstill */\ne();\n";
    let source = Source::of("a.ts", text);
    let left: Vec<&str> = source.code.lines().map(str::trim).collect();
    let code = [
        "",
        "a();",
        "",
        "",
        "b();",
        "fetch(\"http://x/y\");",
        "glob('src/**/*.ts');",
        "c();",
        "d();",
        "",
        "e();",
    ];
    assert_eq!(left, code);
}
