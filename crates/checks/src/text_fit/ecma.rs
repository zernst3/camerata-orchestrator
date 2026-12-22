//! ESLint rows against the texts of the JavaScript, TypeScript, React and Jest rules.

use tree_sitter::Node;

use super::{
    ancestors, collect, comment_beside, first_line, has_word, last_part, named_children, FileText,
    Fit,
};

pub(super) fn fit(file: &FileText, root: Node, lint: &str, line: usize, message: &str) -> Fit {
    let places: Vec<Fit> = match lint {
        "prefer-const" => prefer_const(file, root, line),
        "no-var" => no_var(file, root, line),
        "eqeqeq" => loose_equality(file, root, line),
        "@typescript-eslint/no-explicit-any" => explicit_any(file, root, line),
        "@typescript-eslint/no-non-null-assertion" => non_null(file, root, line),
        "react-hooks/exhaustive-deps" => vec![exhaustive_deps(file, root, line, message)],
        "react-hooks/rules-of-hooks" => hook_call(file, root, line),
        "jest/no-disabled-tests" => vec![disabled_test(file, root, line, message)],
        "jest/valid-title" => vec![test_title(message)],
        _ => return Fit::Fault,
    };
    Fit::heaviest(places).unwrap_or(Fit::Fault)
}

fn on_line<'t>(root: Node<'t>, line: usize, kinds: &[&str]) -> Vec<Node<'t>> {
    collect(root, &|n| {
        n.is_named() && first_line(n) == line && kinds.contains(&n.kind())
    })
}

fn is_function(node: Node) -> bool {
    matches!(
        node.kind(),
        "function_declaration"
            | "function_expression"
            | "function"
            | "arrow_function"
            | "method_definition"
            | "generator_function"
            | "generator_function_declaration"
    )
}

fn field_text<'s>(file: &FileText<'s>, node: Node, field: &str) -> &'s str {
    node.child_by_field_name(field).map_or("", |n| file.text(n))
}

// ── JAVASCRIPT-CONST-DEFAULT-1 ───────────────────────────────────────────────

fn prefer_const(file: &FileText, root: Node, line: usize) -> Vec<Fit> {
    if file.is_not_hand_written() {
        return vec![Fit::Correct("nobody writes this file by hand")];
    }
    let mut places = Vec::new();
    for declaration in collect(root, &|n| {
        n.kind() == "lexical_declaration" && file.text(n).starts_with("let")
    }) {
        for one in named_children(declaration) {
            if one.kind() != "variable_declarator" {
                continue;
            }
            let Some(name) = one.child_by_field_name("name") else {
                continue;
            };
            if first_line(name) > line || super::last_line(name) < line {
                continue;
            }
            let value = field_text(file, one, "value");
            let compiler_owned = ["$state", "$props", "$derived", "$bindable"]
                .iter()
                .any(|rune| value.starts_with(rune));
            let one_changes = name.kind() != "identifier"
                && names_in(file, name)
                    .iter()
                    .any(|bound| is_assigned(file, root, bound));
            places.push(if compiler_owned || one_changes || value.is_empty() {
                Fit::Correct("one of the names changes, gets its first value later or belongs to the framework")
            } else {
                Fit::Fault
            });
        }
    }
    // The lint names the first assignment when it stands after the declaration (`let x; x = 1`).
    let late = on_line(root, line, &["assignment_expression"]);
    if places.is_empty() && !late.is_empty() {
        places.push(Fit::Correct("the name gets its first value later"));
    }
    places
}

/// The names a destructuring pattern binds.
fn names_in<'s>(file: &FileText<'s>, pattern: Node) -> Vec<&'s str> {
    collect(pattern, &|n| {
        matches!(
            n.kind(),
            "identifier" | "shorthand_property_identifier_pattern"
        )
    })
    .into_iter()
    .map(|n| file.text(n))
    .collect()
}

fn is_assigned(file: &FileText, root: Node, name: &str) -> bool {
    !collect(root, &|n| match n.kind() {
        "assignment_expression" | "augmented_assignment_expression" => {
            n.child_by_field_name("left").is_some_and(|left| {
                file.text(left) == name
                    || (left.kind().ends_with("_pattern") && names_in(file, left).contains(&name))
            })
        }
        "update_expression" => field_text(file, n, "argument") == name,
        _ => false,
    })
    .is_empty()
}

// ── JAVASCRIPT-NO-VAR-1 ──────────────────────────────────────────────────────

const OLD_BROWSER: &str = "no const, let, arrow function, class or module syntax stands in this \
     file, so it may be a script that is sent to old browsers without a build step";

fn no_var(file: &FileText, root: Node, line: usize) -> Vec<Fit> {
    if file.is_not_hand_written()
        || crate::dead_code_checker::exclusions::is_declaration_file(file.path)
    {
        return vec![Fit::Correct("nobody writes this file by hand")];
    }
    let old_script = collect(root, &|n| {
        matches!(
            n.kind(),
            "lexical_declaration"
                | "arrow_function"
                | "class_declaration"
                | "import_statement"
                | "export_statement"
                | "template_string"
                | "await_expression"
        ) || (n.kind() == "call_expression" && field_text(file, n, "function") == "require")
    })
    .is_empty()
        && !collect(root, &|n| n.kind() == "variable_declaration").is_empty();
    on_line(root, line, &["variable_declaration"])
        .into_iter()
        .map(|declaration| {
            if ancestors(declaration).any(|n| n.kind() == "ambient_declaration")
                || is_pasted_snippet(file, declaration)
            {
                Fit::Correct("it is a type declaration or a pasted loader snippet")
            } else if old_script {
                Fit::Unclear(OLD_BROWSER)
            } else {
                Fit::Fault
            }
        })
        .collect()
}

/// The loader another company gives out: it queues on `window` and adds its own script tag.
fn is_pasted_snippet(file: &FileText, declaration: Node) -> bool {
    let adds_script = |text: &str| {
        text.contains("createElement(")
            && text.contains("script")
            && (text.contains("insertBefore(") || text.contains("appendChild("))
    };
    if named_children(declaration)
        .into_iter()
        .any(|one| is_window_queue(file, one))
    {
        return adds_script(file.source);
    }
    ancestors(declaration)
        .find(|n| is_function(*n))
        .is_some_and(|f| {
            let text = file.text(f);
            text.len() < 3_000 && adds_script(text)
        })
}

/// `_paq = window._paq = window._paq || []`: a queue that waits for the other script.
fn is_window_queue(file: &FileText, declarator: Node) -> bool {
    let name = field_text(file, declarator, "name");
    let value = field_text(file, declarator, "value");
    let Some((left, right)) = value.split_once("||") else {
        return false;
    };
    let read = left.rsplit('=').next().unwrap_or(left).trim();
    !name.is_empty()
        && read.strip_prefix("window.").unwrap_or(read) == name
        && right.trim_start().starts_with(['[', '{'])
}

// ── JAVASCRIPT-STRICT-EQUALITY-1 ─────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Nothing,
    Text,
    Number,
    Bool,
    Unknown,
}

fn loose_equality(file: &FileText, root: Node, line: usize) -> Vec<Fit> {
    if file.is_not_hand_written() {
        return vec![Fit::Correct("nobody writes this file by hand")];
    }
    collect(root, &|n| {
        n.kind() == "binary_expression"
            && n.child_by_field_name("operator")
                .is_some_and(|op| first_line(op) == line && matches!(op.kind(), "==" | "!="))
    })
    .into_iter()
    .filter_map(|n| {
        let left = n.child_by_field_name("left")?;
        let right = n.child_by_field_name("right")?;
        let (a, b) = (side(file, left), side(file, right));
        let converts = [left, right]
            .into_iter()
            .any(|s| matches!(file.text(s), "0" | "''" | "\"\"" | "true" | "false"));
        Some(if a == Side::Nothing || b == Side::Nothing {
            Fit::Correct("the comparison with null or undefined covers both")
        } else if a != Side::Unknown && b != Side::Unknown {
            if a == b {
                Fit::Correct("both sides have the same type")
            } else {
                Fit::Fault
            }
        } else if converts {
            Fit::Fault
        } else {
            Fit::Unclear("the code here does not show whether both sides always have the same type")
        })
    })
    .collect()
}

/// What an expression certainly is, whatever its parts hold.
fn side(file: &FileText, node: Node) -> Side {
    let text = file.text(node);
    match node.kind() {
        "null" | "undefined" => Side::Nothing,
        "identifier" if text == "undefined" => Side::Nothing,
        "string" | "template_string" => Side::Text,
        "number" => Side::Number,
        "true" | "false" => Side::Bool,
        "parenthesized_expression" => named_children(node)
            .first()
            .map_or(Side::Unknown, |n| side(file, *n)),
        "unary_expression" => match field_text(file, node, "operator") {
            "typeof" => Side::Text,
            "!" => Side::Bool,
            "+" | "-" | "~" => Side::Number,
            "void" => Side::Nothing,
            _ => Side::Unknown,
        },
        "binary_expression" => match field_text(file, node, "operator") {
            "-" | "*" | "/" | "%" | "&" | "|" | "^" | "<<" | ">>" => Side::Number,
            "<" | ">" | "<=" | ">=" | "===" | "!==" | "==" | "!=" | "in" | "instanceof" => {
                Side::Bool
            }
            _ => Side::Unknown,
        },
        "member_expression" if field_text(file, node, "property") == "length" => Side::Number,
        "call_expression" => match field_text(file, node, "function") {
            "String" => Side::Text,
            "Number" | "parseInt" | "parseFloat" => Side::Number,
            "Boolean" => Side::Bool,
            other if other.ends_with(".toString") || other.ends_with(".toLowerCase") => Side::Text,
            _ => Side::Unknown,
        },
        _ => Side::Unknown,
    }
}

// ── JAVASCRIPT-TYPESCRIPT-NO-EXPLICIT-ANY-1 ──────────────────────────────────

const SAID_BESIDE: &str = "a comment stands beside it; whether it gives the reason is for a reader";

const ABOUT_TYPES: &[&str] = &[
    "any", "unknown", "type", "types", "typed", "typing", "typings", "untyped", "generic",
];

fn explicit_any(file: &FileText, root: Node, line: usize) -> Vec<Fit> {
    if file.is_not_hand_written()
        || file.is_test()
        || crate::dead_code_checker::exclusions::is_declaration_file(file.path)
    {
        return vec![Fit::Correct(
            "the file is a test, a type declaration or generated",
        )];
    }
    on_line(root, line, &["predefined_type"])
        .into_iter()
        .filter(|n| file.text(*n) == "any")
        .map(|any| {
            if ancestors(any).any(|n| matches!(n.kind(), "ambient_declaration" | "type_parameters"))
                || in_general_function_type(file, any)
            {
                return Fit::Correct("the type is a type parameter or a general function type");
            }
            match comment_beside(file, root, any) {
                Some(said) if has_word(&said, ABOUT_TYPES) => {
                    Fit::Correct("a comment beside it explains the type")
                }
                Some(_) => Fit::Unclear(SAID_BESIDE),
                None => Fit::Fault,
            }
        })
        .collect()
}

/// `(...args: any[]) => any`, `new (...args: any[]) => T`: a type for every function.
fn in_general_function_type(file: &FileText, any: Node) -> bool {
    ancestors(any)
        .find(|n| {
            matches!(
                n.kind(),
                "function_type" | "constructor_type" | "call_signature" | "construct_signature"
            ) || is_function(*n)
        })
        .filter(|f| !is_function(*f))
        .and_then(|f| f.child_by_field_name("parameters"))
        .is_some_and(|p| {
            let params: String = file.text(p).split_whitespace().collect();
            params.starts_with("(...")
                && (params.ends_with(":any[])") || params.ends_with(":Array<any>)"))
        })
}

// ── JAVASCRIPT-TYPESCRIPT-NO-NON-NULL-ASSERTION-1 ────────────────────────────

/// Words with which a comment gives the reason.
const SAYS_WHY: &[&str] = &[
    "always",
    "never",
    "guarantee",
    "guaranteed",
    "guarantees",
    "ensure",
    "ensured",
    "ensures",
    "exist",
    "exists",
    "checked",
    "present",
    "defined",
    "required",
    "safe",
    "because",
    "since",
    "nonnull",
];

/// Calls that answer nothing when they find nothing.
const LOOKUPS: &[&str] = &[
    "find",
    "findLast",
    "get",
    "match",
    "exec",
    "pop",
    "shift",
    "at",
    "getItem",
    "findOne",
    "findUnique",
    "findFirst",
    "querySelector",
    "getElementById",
    "closest",
];

/// The signed-in user, the parts of an address, the fields of an outside answer.
const FROM_OUTSIDE: &[&str] = &[
    "user",
    "currentUser",
    "session",
    "params",
    "searchParams",
    "query",
    "data",
    "body",
];

fn can_be_missing(file: &FileText, value: Node) -> bool {
    match value.kind() {
        "call_expression" => LOOKUPS.contains(&last_part(field_text(file, value, "function"))),
        "identifier" => FROM_OUTSIDE.contains(&file.text(value)),
        "member_expression" => {
            FROM_OUTSIDE.contains(&field_text(file, value, "property"))
                || FROM_OUTSIDE.contains(&last_part(field_text(file, value, "object")))
        }
        _ => false,
    }
}

fn non_null(file: &FileText, root: Node, line: usize) -> Vec<Fit> {
    if file.is_not_hand_written() || file.is_test() {
        return vec![Fit::Correct("the file is a test or generated")];
    }
    on_line(root, line, &["non_null_expression"])
        .into_iter()
        .map(|node| non_null_place(file, root, node))
        .collect()
}

fn non_null_place(file: &FileText, root: Node, node: Node) -> Fit {
    let Some(value) = named_children(node).first().copied() else {
        return Fit::Fault;
    };
    let text = file.text(value);
    if is_page_root(file, value) {
        return Fit::Correct("it is the root element of the page");
    }
    let functions: Vec<Node> = ancestors(node).filter(|n| is_function(*n)).collect();
    if text.starts_with("process.env.")
        || text.starts_with("process.env[")
        || text.starts_with("import.meta.env.")
    {
        return if functions.is_empty() {
            Fit::Correct("the setting is read once when the app starts")
        } else {
            Fit::Unclear(
                "a required setting; whether the app stops at once without it is not shown",
            )
        };
    }
    if was_just_checked(file, node, value) {
        return Fit::Correct("the value was checked just before");
    }
    match comment_beside(file, root, node) {
        Some(said) if has_word(&said, SAYS_WHY) => {
            return Fit::Correct("a comment beside it gives the reason")
        }
        Some(_) => return Fit::Unclear(SAID_BESIDE),
        None => {}
    }
    if text.ends_with(".current") {
        return if functions.len() > 1 {
            Fit::Correct("the reference is filled before this function runs")
        } else {
            Fit::Unclear("a ref; whether it is set when this line runs is not shown")
        };
    }
    if can_be_missing(file, value) && !mentioned_in_a_check(file, node, text) {
        Fit::Fault
    } else {
        Fit::Unclear("the code here does not show whether the value can be missing")
    }
}

/// The element a page is drawn into: looked up by id and handed to the framework, or named so.
fn is_page_root(file: &FileText, value: Node) -> bool {
    if value.kind() != "call_expression" {
        return false;
    }
    let called = field_text(file, value, "function");
    if !(called.ends_with("getElementById") || called.ends_with("querySelector")) {
        return false;
    }
    let id = field_text(file, value, "arguments")
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
        .to_ascii_lowercase();
    matches!(
        id.as_str(),
        "root" | "app" | "__next" | "main" | "container" | "app-root"
    ) || ancestors(value)
        .filter(|n| n.kind() == "call_expression")
        .any(|n| {
            let f = field_text(file, n, "function");
            matches!(last_part(f), "createRoot" | "hydrateRoot" | "mount")
        })
}

/// `map.has(key)` before `map.get(key)!`, in the same function.
fn was_just_checked(file: &FileText, node: Node, value: Node) -> bool {
    let called = field_text(file, value, "function");
    let Some(holder) = called.strip_suffix(".get") else {
        return false;
    };
    let check = format!("{holder}.has{}", field_text(file, value, "arguments"));
    code_before(file, node).contains(&check)
}

/// Whether an `if`, `&&` or `?` before the place in the same function names the value.
fn mentioned_in_a_check(file: &FileText, node: Node, text: &str) -> bool {
    code_before(file, node).lines().any(|l| {
        l.contains(text)
            && ["if (", "if(", "&&", " ? ", "assert", "invariant("]
                .iter()
                .any(|c| l.contains(c))
    })
}

/// The enclosing function's text up to `node` (the file's, at the top level).
fn code_before<'s>(file: &FileText<'s>, node: Node) -> &'s str {
    let start = ancestors(node)
        .filter(|n| is_function(*n))
        .last()
        .map_or(0, |f| f.start_byte());
    file.source.get(start..node.start_byte()).unwrap_or("")
}

// ── JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1 ───────────────────────────────────────

fn exhaustive_deps(file: &FileText, root: Node, line: usize, message: &str) -> Fit {
    let m = message;
    if m.contains("missing dependenc") {
        let array = on_line(root, line, &["array"]).into_iter().last();
        return match array.and_then(|a| hook_call_of(file, a)) {
            Some(call) => match comment_in_hook(file, root, call) {
                Some(_) => Fit::Unclear(
                    "a comment stands beside the effect; whether it says why the old value is \
                     wanted, and the code bears that out, is for a reader",
                ),
                None => Fit::Fault,
            },
            None => Fit::Fault,
        };
    }
    // An extra value restarts the effect, and an effect without an array runs after every render:
    // the text calls both correct. A listed value that changes on every render is listed.
    if m.contains("unnecessary dependenc")
        || m.contains("Without a list of dependencies")
        || m.contains("change on every render")
        || m.contains("to change on every")
    {
        return Fit::Correct(
            "the list has more than it needs or is left out, which is slower and not wrong",
        );
    }
    Fit::Unclear(
        "the check could not read the array or the function, so no left out value is shown",
    )
}

fn hook_call_of<'t>(file: &FileText, array: Node<'t>) -> Option<Node<'t>> {
    let call = array.parent()?.parent()?;
    (call.kind() == "call_expression" && field_text(file, call, "function").contains("use"))
        .then_some(call)
}

/// A comment above the hook, beside its array, or as the last words of its function.
fn comment_in_hook(file: &FileText, root: Node, call: Node) -> Option<String> {
    comment_beside(file, root, call).or_else(|| {
        let end = super::last_line(call);
        collect(call, &|n| {
            n.kind() == "comment" && first_line(n) + 2 >= end && first_line(n) <= end
        })
        .into_iter()
        .find_map(|n| super::comment_words(file.text(n)))
    })
}

// ── JAVASCRIPT-REACT-RULES-OF-HOOKS-1 ────────────────────────────────────────

fn hook_call(file: &FileText, root: Node, line: usize) -> Vec<Fit> {
    let imports_from = |names: &[&str]| {
        collect(root, &|n| n.kind() == "import_statement")
            .iter()
            .any(|n| {
                let from = field_text(file, *n, "source").trim_matches(['\'', '"']);
                names.iter().any(|name| {
                    from == *name
                        || from.starts_with(&format!("{name}/"))
                        || from.ends_with(&format!("/{name}"))
                })
            })
    };
    let source = file.source;
    let has_react = imports_from(&["react", "preact", "preact/hooks", "react-dom", "next"])
        || source.contains("react")
        || source.contains("React.");
    let other_framework = imports_from(&[
        "vue",
        "@vueuse/core",
        "pinia",
        "vue-router",
        "vue-i18n",
        "nuxt",
        "#imports",
        "#app",
        "@nuxt/kit",
        "svelte",
        "h3",
    ]);
    on_line(root, line, &["call_expression"])
        .into_iter()
        .filter_map(|call| {
            let name = field_text(file, call, "function");
            let name = name.strip_prefix("React.").unwrap_or(name);
            if !name.starts_with("use") {
                return None;
            }
            let functions: Vec<Node> = ancestors(call).filter(|n| is_function(*n)).collect();
            Some(
                if name == "use" && functions.iter().any(|f| has_param(file, *f, "use")) {
                    Fit::Correct("it is the function of a test fixture")
                } else if other_framework && !has_react {
                    Fit::Correct("the file uses another framework")
                } else if functions.iter().any(|f| is_render_hook_callback(file, *f)) {
                    Fit::Correct("the test helper renders the hook")
                } else if has_react {
                    Fit::Fault
                } else {
                    Fit::Unclear("nothing in this file shows that the function is a React hook")
                },
            )
        })
        .collect()
}

fn has_param(file: &FileText, function: Node, name: &str) -> bool {
    let params = function
        .child_by_field_name("parameters")
        .or_else(|| function.child_by_field_name("parameter"));
    params.is_some_and(|p| {
        file.text(p) == name
            || named_children(p).into_iter().any(|one| {
                let own = one.child_by_field_name("pattern").unwrap_or(one);
                file.text(own) == name
            })
    })
}

fn is_render_hook_callback(file: &FileText, function: Node) -> bool {
    function
        .parent()
        .and_then(|args| args.parent())
        .is_some_and(|call| {
            call.kind() == "call_expression"
                && field_text(file, call, "function").ends_with("renderHook")
        })
}

// ── JAVASCRIPT-TESTING-NO-DISABLED-TESTS-1, TESTING-AS-DOCUMENTATION-1 ───────

fn disabled_test(file: &FileText, root: Node, line: usize, message: &str) -> Fit {
    // `it('later')` with no body is a todo entry.
    if message.contains("missing function argument") {
        return Fit::Correct("the test has no body yet and reads like a to-do");
    }
    let Some(call) = on_line(root, line, &["call_expression"]).into_iter().next() else {
        return Fit::Fault;
    };
    let args = call
        .child_by_field_name("arguments")
        .map(named_children)
        .unwrap_or_default();
    // A first argument that is neither a title nor a body is the condition of the skip.
    let conditional = args.first().is_some_and(|first| {
        !matches!(first.kind(), "string" | "template_string") && !is_function(*first)
            || (is_function(*first) && args.get(1).is_some_and(|n| n.kind() == "string"))
    });
    let title_says_why = args
        .iter()
        .take(2)
        .filter(|n| matches!(n.kind(), "string" | "template_string"))
        .any(|n| gives_a_reason(file.text(*n)));
    if conditional || title_says_why || comment_beside(file, root, call).is_some() {
        Fit::Correct("the skip has a condition or a reason")
    } else {
        Fit::Fault
    }
}

/// Whether a title or the text of a skip says why: a word for a reason, a ticket or a link.
fn gives_a_reason(text: &str) -> bool {
    const REASONS: &[&str] = &[
        "because",
        "until",
        "blocked",
        "waiting",
        "need",
        "needs",
        "require",
        "requires",
        "broken",
        "flaky",
        "todo",
        "fixme",
        "see",
        "pending",
        "unsupported",
        "skipped",
    ];
    has_word(text, REASONS)
        || text.contains("https://")
        || text
            .split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '#')))
            .any(is_ticket)
}

/// `#123`, `ABC-123`.
fn is_ticket(word: &str) -> bool {
    let (before, number) = match word.strip_prefix('#') {
        Some(number) => ("AB", number),
        None => word.split_once('-').unwrap_or(("", "")),
    };
    before.len() >= 2
        && before.chars().all(|c| c.is_ascii_uppercase())
        && !number.is_empty()
        && number.chars().all(|c| c.is_ascii_digit())
}

/// Only an empty title is a fault; a name with a prefix, a space or a class in place of a text
/// is a habit.
fn test_title(message: &str) -> Fit {
    if message.contains("empty title") {
        Fit::Fault
    } else {
        Fit::Correct("the title is a habit")
    }
}
