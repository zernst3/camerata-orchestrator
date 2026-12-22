#!/usr/bin/env bash
# Tests scripts/check-clickthrough-early-reads.py: the repository's own click-throughs are clean, a
# planted early read is named with its line, and a read that waited is not. No network, no app.
# Kept to bash 3.2, the bash macOS ships.
set -u
export PYTHONDONTWRITEBYTECODE=1

here="$(cd "$(dirname "$0")" && pwd)"
check="$here/check-clickthrough-early-reads.py"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
failed=0
fail() { echo "FAIL: $*" >&2; failed=$((failed + 1)); }

# plant <body>: a tests folder with one click-through that has the body.
plant() {
  rm -rf "$work/tests"
  mkdir -p "$work/tests/clickthrough"
  printf 'fn planted() {\n%s\n}\n' "$1" > "$work/tests/clickthrough/planted file.rs"
}
# named <what> <line> <body>: the check fails and names that line of the planted file.
named() {
  plant "$3"
  out="$(python3 "$check" "$work/tests" 2>&1)"
  code=$?
  [ "$code" -eq 1 ] || fail "$1: exit $code, wanted 1: $out"
  case "$out" in
    *"planted file.rs:$2: planted reads the page once"*) ;;
    *) fail "$1: line $2 is not named: $out" ;;
  esac
}
# clean <what> <body>: the check passes.
clean() {
  plant "$2"
  out="$(python3 "$check" "$work/tests" 2>&1)"
  code=$?
  [ "$code" -eq 0 ] || fail "$1: exit $code, wanted 0: $out"
}

# ── The repository's own click-throughs ──
out="$(python3 "$check" "$here/../crates/ui/tests" 2>&1)" || fail "the click-throughs read too early: $out"

# ── Named ──
named "a string read after an open" 3 'let stack = Stack::open_app(Seed::Base);
let a = stack.js_string("T.find('"'label', 'high'"').textContent");'
named "a count after an open" 3 'let stack = Stack::open(Seed::Base);
assert_eq!(stack.js("T.count('"'.row'"')"), 1);'
named "a text after a press" 4 'stack.wait_text(".h1", "Rules");
stack.click(".tab", "Rules");
let a = stack.text(".h1");'
named "a read after a drag" 4 'stack.wait_text(".h1", "Rules");
stack.drag((1.0, 1.0), (9.0, 1.0));
let a = stack.js("T.count('"'.row'"')");'
named "a read after a restart" 3 'let stack = stack.restart_app();
let a = stack.page_text();'
named "the strip after an open" 3 'let stack = Stack::open(Seed::Base);
assert_eq!(stack.strip().held, 1);'
named "a read after a helper that opens and waits for something else" 5 'fn open_it(stack: &Stack) { stack.click("a", ""); stack.wait_text("b", ""); }
let x = 1;
open_it(&stack);
let a = stack.text("c");'
named "a read in a helper called after a press" 4 'fn value(stack: &Stack) -> String { stack.text("c") }
stack.click("a", "");
let a = value(&stack);'
named "a read in a closure called after a press" 4 'let value = |s: &Stack| s.text("c");
stack.click("a", "");
let a = value(&stack);'
named "a read over several lines" 4 'stack.click("a", "");
let a = stack
    .text("c");'
named "a script that changes a control is a press" 3 'stack.js("s.dispatchEvent(new Event('"'change'"'))");
let a = stack.text("c");'
named "an excuse with no reason" 4 'stack.click("a", "");
// read at once:
let a = stack.text("c");'
named "a wait named in a comment only" 4 'stack.click("a", "");
// stack.wait_text("c", "");
let a = stack.text("c");'
named "a wait named in a string only" 4 'stack.click("a", "");
let b = "stack.wait_text(c)";
let a = stack.text("c");'
named "a raw string that holds a quote" 4 'let r = r#"a " stack.wait_text("#;
stack.click("a", "");
let a = stack.text("c");'

# ── Not named ──
clean "a read after a wait" 'stack.click("a", "");
stack.wait_text("c", "x");
let a = stack.text("c");'
clean "a wait that reads" 'stack.click("a", "");
stack.wait_reads("the row", "T.count('"'.row'"')", 1);
assert_eq!(stack.js("T.count('"'.row'"')"), 1);'
clean "a read inside a wait" 'stack.click("a", "");
stack.wait_on_state("it", || stack.toasts().len() > 1, || stack.page_text());'
clean "a loop that polls" 'stack.click("a", "");
while !stack.js_bool("T.has('"'a'"')") { sleep(); }'
clean "a read with a reason" 'stack.click("a", "");
// read at once: the script answers itself
let a = stack.text("c");'
clean "what the browser holds" 'let stack = Stack::open(Seed::Base);
let a = stack.js_string("localStorage.getItem('"'a'"')");'
clean "a script whose answer is not looked at" 'stack.click("a", "");
stack.js("window.scrollTo(0, 0)");'
clean "a press named in a comment" 'stack.wait_text("c", "x");
// stack.click("a", "");
let a = stack.text("c");'
clean "a closure that is never called" 'stack.click("a", "");
let value = |s: &Stack| { s.text("c") };'

# ── Nothing to check, and a byte that is not UTF-8 ──
mkdir -p "$work/empty"
python3 "$check" "$work/empty" > /dev/null 2>&1
[ $? -eq 2 ] || fail "a folder with no click-through did not exit 2"
plant 'stack.click("a", "");
let a = stack.text("c");'
printf '// \351\n' >> "$work/tests/clickthrough/planted file.rs"
python3 "$check" "$work/tests" > /dev/null 2>&1
[ $? -eq 1 ] || fail "a file that is not UTF-8 hid an early read"

if [ "$failed" -ne 0 ]; then
  echo "test-check-clickthrough-early-reads: $failed failed" >&2
  exit 1
fi
echo "test-check-clickthrough-early-reads: ok"
