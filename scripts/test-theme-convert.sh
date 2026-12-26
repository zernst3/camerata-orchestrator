#!/usr/bin/env bash
# Shell test for scripts/theme-convert.py (#208): a small made-up stylesheet and made-up values, so
# nothing is built or downloaded and the real style.rs may change without touching this test.
#
#   scripts/test-theme-convert.sh
#
# The browser half of the proof, scripts/theme-compare.cjs, needs a browser and is run by hand.
set -u
export PYTHONDONTWRITEBYTECODE=1
HERE="$(cd "$(dirname "$0")" && pwd)"
CONVERT="${THEME_CONVERT:-$HERE/theme-convert.py}"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
failures=0
scenario=""
fail() {
  echo "FAIL [$scenario]: $1" >&2
  [ -f "$T/out" ] && sed 's/^/    /' "$T/out" >&2
  failures=$((failures + 1))
}
run() { python3 "$CONVERT" --values "$T/values.json" --style "$1" "${@:2}" > "$T/out" 2>&1; }
has() { grep -qF -- "$2" "$1" || fail "expected in $(basename "$1"): $2"; }
lacks() { ! grep -qF -- "$2" "$1" || fail "not expected in $(basename "$1"): $2"; }

# Values: every name the script can choose, with today's value for the few the sample uses.
python3 - "$CONVERT" "$T/values.json" <<'PY'
import json, re, sys
text = open(sys.argv[1], encoding="utf-8").read()
names = set(re.findall(r'"([a-z][a-z0-9]*(?:-[a-z0-9]+)+|text|panel|control|action|focus|selected|good|warn|danger|info|question|shade|sheen|well|divider|curve|ground)"', text))
for kind in ("good", "warn", "danger", "info", "question"):
    names |= {f"{kind}-{part}" for part in ("fill", "line", "strong", "solid")}
today = {"text": "#f1ede9", "action-line": "#ca8a04", "selected": "#ca8a04", "hover-outline": "#ca8a04",
         "focus": "#ca8a04", "danger": "#f87171", "size-body": "13px", "space-4": "8px",
         "corner-small": "5px", "time-hover": "0.25s", "badge-special": "#f87171",
         "window": "radial-gradient(circle,#242220 0%,#121110 100%)",
         "raise-control": "0 2px 6px rgba(0,0,0,0.4)", "selected-fill-low": "rgba(80,50,0,0.6)",
         "selected-low": "#ca8a04"}
kinds = {"window": "Paint", "size-body": "TextSize", "space-4": "Space"}
rules = {"badge-special": {"rule": [".badge.special", "color"]}, "window": {"rule": [".stage", "background"]}}
names |= set(today)
json.dump({"values": [{"name": n, "css": f"--cam-{n}", "group": "All", "kind": kinds.get(n, "Color"),
                       "what": n, "source": rules.get(n, {}),
                       "today": today.get(n, f"none-{n}")} for n in sorted(names)], "near": []},
          open(sys.argv[2], "w", encoding="utf-8"))
PY

cat > "$T/style.rs" <<'RS'
//! Made up.
pub const GLOBAL_CSS: &str = r#"
/* a comment with { a bracket; and #ca8a04 */
:root { --ink: #f1ede9; --accent: #ca8a04; --mine: 3px; }
.line { border-left: 2px solid var(--accent); padding: 8px 0; font-size: 13px; width: 13px; }
.chip:hover { border-color: var(--accent); transition: border-color .25s; }
.chip.active { background: var(--accent); }
.chip:focus-visible { outline: 2px solid var(--accent); border-radius: 5px; }
.chip::after { content: "} #ca8a04 ;"; box-shadow: 0 2px 6px rgba(0, 0, 0, 0.4); }
.wrong { color: #F87171 !important; }
.badge.special { color: #f87171; }
.fallback { border-color: var(--accent, #123); color: var(--local, #f87171); }
@media (max-width: 900px) { .wrong { color: #f87171; } }
.bombe-drum { fill: #123456; }
"#;
pub const AFTER: &str = "kept";
RS
cp "$T/style.rs" "$T/before.rs"

scenario="a use is named by what it is for"
if ! run "$T/style.rs" convert --out "$T/new.rs"; then
  fail "convert failed, so nothing else can be tested"
  exit 1
fi
has "$T/new.rs" 'border-left: 2px solid var(--cam-action-line); padding: var(--cam-space-4) 0; font-size: var(--cam-size-body); width: 13px;'
has "$T/new.rs" '.chip:hover { border-color: var(--cam-hover-outline); transition: border-color var(--cam-time-hover); }'
has "$T/new.rs" '.chip.active { background: var(--cam-selected); }'
has "$T/new.rs" 'outline: 2px solid var(--cam-focus); border-radius: var(--cam-corner-small);'
has "$T/new.rs" '.wrong { color: var(--cam-danger) !important; }'
has "$T/new.rs" '.badge.special { color: var(--cam-badge-special); }'
has "$T/new.rs" '.fallback { border-color: var(--cam-action-line); color: var(--local, var(--cam-danger)); }'
has "$T/new.rs" '--accent: var(--cam-action-line); --mine: 3px;'

scenario="what is no style stays"
has "$T/new.rs" '/* a comment with { a bracket; and #ca8a04 */'
has "$T/new.rs" 'content: "} #ca8a04 ;"; box-shadow: var(--cam-raise-control);'
has "$T/new.rs" '.bombe-drum { fill: #123456; }'
has "$T/new.rs" 'pub const AFTER: &str = "kept";'
cmp -s "$T/style.rs" "$T/before.rs" || fail "the source was changed"

scenario="a second run changes nothing"
run "$T/new.rs" convert --out "$T/again.rs" || fail "convert failed"
cmp -s "$T/new.rs" "$T/again.rs" || fail "the second run changed the file"

scenario="check finds a changed value, a lost rule and an unknown name"
run "$T/style.rs" check "$T/style.rs" "$T/new.rs" || fail "the converted file should say the same"
sed 's/--cam-danger: #f87171/--cam-danger: #f87172/' "$T/new.rs" > "$T/bad.rs"
run "$T/style.rs" check "$T/style.rs" "$T/bad.rs" && fail "a changed value was not found"
has "$T/out" '.wrong { color: #f87171 !important } became color: #f87172'
grep -v '^\.chip\.active' "$T/new.rs" > "$T/bad.rs"
run "$T/style.rs" check "$T/style.rs" "$T/bad.rs" && fail "a lost rule was not found"
sed 's/var(--cam-hover-outline)/var(--cam-no-such)/' "$T/new.rs" > "$T/bad.rs"
run "$T/style.rs" check "$T/style.rs" "$T/bad.rs" && fail "an unknown name was not found"

scenario="a new value stops the run until it has a name"
sed 's/^\.wrong/.newer { color: #c0392b; }\n.wrong/' "$T/new.rs" > "$T/later.rs"
rm -f "$T/none.rs"
run "$T/later.rs" convert --out "$T/none.rs" && fail "convert went on without a name"
has "$T/out" '#c0392b  (would be danger-near-1)'
[ ! -e "$T/none.rs" ] || fail "a file was written"
run "$T/later.rs" names --write --near "$T/near.rs" || fail "names failed"
has "$T/near.rs" 'near("danger-near-1", "danger", "#c0392b"),'
python3 - "$T/values.json" <<'PY'
import json, sys
data = json.load(open(sys.argv[1], encoding="utf-8"))
data["near"] = [{"name": "danger-near-1", "of": "danger", "today": "#c0392b"},
                {"name": "danger-near-2", "of": "danger", "today": "#c0392c"}]
json.dump(data, open(sys.argv[1], "w", encoding="utf-8"))
PY
run "$T/later.rs" convert --in-place || fail "convert failed once the value had a name"
has "$T/later.rs" '.newer { color: var(--cam-danger-near-1); }'
has "$T/later.rs" '--cam-danger-near-1: #c0392b;'

scenario="names in use are kept, names out of use go"
run "$T/later.rs" names --write --near "$T/near.rs" || fail "names failed"
has "$T/near.rs" '"danger-near-1"'
lacks "$T/near.rs" '"danger-near-2"'

scenario="a second run finds nothing left, a new fixed value is found"
run "$T/new.rs" left || fail "a converted file should have nothing left"
sed 's/^\.wrong/.newer { color: #f87171; }\n.wrong/' "$T/new.rs" > "$T/bad.rs"
run "$T/bad.rs" left && fail "a fixed value was not found"
has "$T/out" '#f87171  should be var(--cam-danger)'

# Each of these would look different after the change, so nothing may be written.
root=':root { --ink: #f1ede9; --accent: #ca8a04; }'
refused() { # what it must say, stylesheet
  printf '%s\n' "$2" > "$T/odd.css"
  rm -f "$T/none.rs"
  run "$T/odd.css" convert --out "$T/none.rs" && fail "it was accepted"
  has "$T/out" "$1"
  lacks "$T/out" Traceback
  [ ! -e "$T/none.rs" ] || fail "a file was written"
}
accepted() { # what must stand in the result, stylesheet
  printf '%s\n' "$2" > "$T/odd.css"
  if run "$T/odd.css" convert --out "$T/odd-new.css"; then has "$T/odd-new.css" "$1"; else fail "it was refused"; fi
}
scenario="an old variable set inside a rule stops the run"
refused '.b { --accent: red }' "$root .b { --accent: red; } .b .a { color: var(--accent); }"
scenario="a second :root for narrow windows stops the run"
refused '@media (max-width: 900px) :root { --accent: red }' \
  "$root @media (max-width: 900px) { :root { --accent: red; } } .a { color: var(--accent); }"
scenario="quoted text and addresses are left alone"
accepted 'background: url("data:x#f87171")' "$root .a { background: url(\"data:x#f87171\"); }"
accepted 'fill: url(#f87171)' "$root .a { fill: url(#f87171); }"
accepted 'fill: url(#name)' "$root .a { fill: url(#name); }"
scenario="a value the browser ignores today stops the run"
refused "'foo' does not belong there" "$root .a { color: #f87171 foo; }"
refused '2 values where 1 fit' "$root .a { color: #f87171 #f87171; }"

scenario="check finds the same four"
says() { # old, new: they have to be told apart
  printf '%s\n' "$root :root { --cam-a: #ca8a04; --cam-d: #f87171; } $1" > "$T/odd.css"
  printf '%s\n' "$root :root { --cam-a: #ca8a04; --cam-d: #f87171; } $2" > "$T/odd-new.css"
  run "$T/odd.css" check "$T/odd.css" "$T/odd-new.css" && fail "taken for the same: $2"
}
says '.b { --accent: red; } .b .a { color: var(--accent); }' '.b { --accent: red; } .b .a { color: var(--cam-a); }'
says '@media print { :root { --accent: red; } } .a { color: var(--accent); }' \
  '@media print { :root { --accent: red; } } .a { color: var(--cam-a); }'
says '.a { background: url("x#f87171"); }' '.a { background: url("xvar(--cam-d)"); }'
says '.a { color: #f87171 foo; }' '.a { color: var(--cam-d) foo; }'

scenario="four digits are a colour, and what is skipped is said"
accepted '.a { color: var(--cam-danger); }' "$root .a { color: #f87171ff; }"
accepted 'margin: -4px' "$root .a { margin: -4px; width: calc(100% - 8px); padding: calc(1px + 8px); color: RED; background: hsl(1 2% 3%); border-width: 8PX; border-color: rgb(1 2 3 / 50%); }"
for what in 'negative margins, 1' 'lengths in calc(), 2' 'colours by name, 1' 'colours as hsl() and the like, 1' \
  'values in capitals, 1' 'colours in a spelling it does not read, 1'; do
  has "$T/out" "left as it is: $what"
done
printf '%s\n' "$root .a { color: #f00a; }" > "$T/odd.css"
run "$T/odd.css" convert --out "$T/none.rs" && fail "a new value was accepted"
has "$T/out" '#ff0000aa  (would be danger-near-'
lacks "$T/out" Traceback

scenario="a whole shading with a name goes as one"
accepted '.stage { background: var(--cam-window); }' \
  "$root .stage { background: radial-gradient(circle, #242220 0%, #121110 100%); }"

scenario="a fixed amber on something selected means the selection"
accepted '.pick.on { background: linear-gradient(var(--cam-selected-fill-low), ' \
  "$root .pick.on { background: linear-gradient(rgba(80,50,0,0.6), var(--accent)); }"

scenario="a broken stylesheet is refused"
printf '.a { color: #f87171; ' > "$T/broken.css"
run "$T/broken.css" convert --out "$T/none.rs" && fail "a broken stylesheet was accepted"
has "$T/out" 'ends inside a rule'

if [ "$failures" -ne 0 ]; then
  echo "test-theme-convert: $failures failure(s)" >&2
  exit 1
fi
echo "test-theme-convert: ok"
