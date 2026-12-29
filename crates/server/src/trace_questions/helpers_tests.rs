use std::collections::BTreeSet;

use super::{decides, throws_for};
use crate::trace_questions::refusal::{Kind, Looks};
use crate::trace_questions::source::Source;

/// Every call is a check here, as `startsWith` is.
const KIND: Kind<'static> = Kind {
    counts: &|_, _| {
        Some(Looks {
            is_async: false,
            of: None,
        })
    },
    throws: &|_| None,
    is_list: &|_, _| true,
    same: None,
};

#[test]
fn a_function_throws_for_what_it_looks_at() {
    let of = |code: &str| {
        let source = Source::of("a.ts", code);
        let function = source.functions.iter().min_by_key(|f| f.range.start);
        throws_for(&source, function.unwrap(), &KIND)
    };
    let second = of(
        "export async function own(user, path) {\n  const full = resolve(path);\n  \
         if (!full.startsWith(ROOT)) throw new Error('no');\n}\n",
    );
    assert_eq!(second, Some(BTreeSet::from([(1, String::new())])));
    for code in [
        "function own(path) {\n  if (!path.startsWith(ROOT)) return false;\n}\n",
        "function own(path) {\n  if (!ready) throw new Error('no');\n}\n",
        "function own(path) {\n  return path.startsWith(ROOT);\n}\n",
        "function own(path) {\n  try {\n    if (!path.startsWith(ROOT)) throw new Error('no');\n  \
         } catch (e) { log(e); }\n}\n",
    ] {
        assert_eq!(of(code), None, "{code}");
    }
}

#[test]
fn a_function_is_a_check_only_when_what_it_is_handed_decides() {
    let of = |code: &str| {
        let source = Source::of("a.ts", code);
        let function = source.functions.iter().min_by_key(|f| f.range.start);
        decides(&source, function.unwrap(), &KIND)
    };
    for code in [
        "const own = (path) => path.startsWith(ROOT);\n",
        "function own(path) {\n  return path.startsWith(ROOT);\n}\n",
        "function own(path) {\n  if (!path.startsWith(ROOT)) return false;\n  return true;\n}\n",
    ] {
        assert_eq!(
            of(code),
            Some(BTreeSet::from([(0, String::new())])),
            "{code}"
        );
    }
    for code in [
        "const own = (path) => true;\n",
        "const own = (path) => !!path;\n",
        "const own = (path) => typeof path === 'string';\n",
        "const own = (path) => path.length < 100;\n",
        "const own = (path) => path.startsWith(ROOT) || true;\n",
        "const own = (path) => !path.includes('..');\n",
        "const own = (path) => path === path;\n",
        "function own(path) {\n  console.log(path);\n  return true;\n}\n",
    ] {
        assert_eq!(of(code), None, "{code}");
    }
    let second = "function own(path, user) {\n  return user.id === LAST;\n}\n";
    assert_eq!(of(second), Some(BTreeSet::from([(1, ".id".to_string())])));
}
