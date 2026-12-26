#!/usr/bin/env python3
"""Rewrites the fixed values of crates/ui/src/style.rs to the shared ones (#208), and proves that
the result says the same.

The shared values and what each is for are in crates/ui-core/src/theme_values/. This script knows
only how a place in the stylesheet is read: what a declaration colours, whether the rule is about
pointing, the keyboard or a selection, and whether it styles a control. It can be run again on any
later style.rs, a converted one included.

    scripts/theme-convert.py list                 # what style.rs has, counted and grouped (Markdown)
    scripts/theme-convert.py names --write        # name every value that is new in style.rs
    scripts/theme-convert.py convert --out FILE   # write the converted file; style.rs stays as it is
    scripts/theme-convert.py convert --in-place   # the real change
    scripts/theme-convert.py check OLD NEW        # do two stylesheets say the same?
    scripts/theme-convert.py left                 # is anything left to convert? For after the change

Every command takes --style FILE (default: the style.rs of this checkout) and --values FILE, the
JSON of `cargo run -p camerata-ui-core --example theme_values -- json`, which it runs otherwise.
After `convert`, scripts/theme-compare.cjs compares the two files in a real browser.

`convert` stops and writes nothing when a value has no name yet, when the check fails, or when it
cannot know that the look stays: an old variable that is set anywhere but in the plain :root rule,
or a value the browser may be ignoring today. What it leaves as it is, it counts and says.
Python 3 standard library only.
"""

import argparse
import colorsys
import json
import os
import re
import subprocess
import sys
from collections import Counter, defaultdict

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
STYLE = os.path.join(ROOT, "crates/ui/src/style.rs")
NEAR = os.path.join(ROOT, "crates/ui-core/src/theme_values/near.rs")
START = "/* theme values: written by scripts/theme-convert.py */"
END = "/* theme values: end */"

# The machine in the background is drawn by its own rules and its colours are its own. The 3D
# background (#1176) replaces them, so they stay as they are.
MACHINE = re.compile(r"\.(bombe-(?!overlay|toggle|bg-label|preview|settings)|bg-bombe|rotor)")
CONTROL = re.compile(
    r"(^|[.\s>-])(btn|button|chip|tab|toggle|switch|fab|select|option|picker|crumb|send|pill|seg)"
    r"(?=$|[-.:\[\s])|(btn|button|-tab|-chip|-toggle|-switch|-fab|-select|-option|-send|-pill)\b"
)
FIELD = re.compile(r"(^|[\s.>-])(input|textarea|select)(?=$|[-.:\[\s])|-(input|textarea|text)\b")
SELECTED = re.compile(
    r"\.(on|active|selected|sel|current|chosen|picked)(?![\w-])"
    r"|\[aria-(selected|pressed|checked|current)[^\]]*\]|\[data-chorale-row-selected=\"true\"\]"
)
FOCUS = re.compile(r":focus|\.focused(?![\w-])")
# Outlines left from the light look the app once had; their hue says "danger" but they never did.
OLD_ACCENT = {"#efd9d0", "#e5c9bd"}

COLOR = re.compile(r"#(?:[0-9a-fA-F]{3,4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})\b|rgba?\((?:[^()]|\([^()]*\))*\)")
INNER = r"(?:[^()]|\((?:[^()]|\([^()]*\))*\))*"
VAR = re.compile(r"var\((--[\w-]+)(?:,(" + INNER + r"))?\)")
TIME = re.compile(r"(?<![\w.#-])(\d*\.?\d+)(ms|s)\b")
PX = re.compile(r"(?<![\w.#-])(\d*\.?\d+)px\b")
EM = re.compile(r"(?<![\w.#])(-?\d*\.?\d+)em\b")

# What a declaration may hold besides numbers, colours and functions. Anything else may be a slip
# that the browser ignores today. With a variable in it the browser no longer ignores it: the
# property falls back to nothing. So such a value is not converted but reported.
NAMED_COLORS = set("""
aliceblue antiquewhite aqua aquamarine azure beige bisque black blanchedalmond blue blueviolet brown
burlywood cadetblue chartreuse chocolate coral cornflowerblue cornsilk crimson cyan darkblue darkcyan
darkgoldenrod darkgray darkgreen darkgrey darkkhaki darkmagenta darkolivegreen darkorange darkorchid
darkred darksalmon darkseagreen darkslateblue darkslategray darkslategrey darkturquoise darkviolet
deeppink deepskyblue dimgray dimgrey dodgerblue firebrick floralwhite forestgreen fuchsia gainsboro
ghostwhite gold goldenrod gray green greenyellow grey honeydew hotpink indianred indigo ivory khaki
lavender lavenderblush lawngreen lemonchiffon lightblue lightcoral lightcyan lightgoldenrodyellow
lightgray lightgreen lightgrey lightpink lightsalmon lightseagreen lightskyblue lightslategray
lightslategrey lightsteelblue lightyellow lime limegreen linen magenta maroon mediumaquamarine
mediumblue mediumorchid mediumpurple mediumseagreen mediumslateblue mediumspringgreen mediumturquoise
mediumvioletred midnightblue mintcream mistyrose moccasin navajowhite navy oldlace olive olivedrab
orange orangered orchid palegoldenrod palegreen paleturquoise palevioletred papayawhip peachpuff peru
pink plum powderblue purple rebeccapurple red rosybrown royalblue saddlebrown salmon sandybrown
seagreen seashell sienna silver skyblue slateblue slategray slategrey snow springgreen steelblue tan
teal thistle tomato turquoise violet wheat white whitesmoke yellow yellowgreen""".split())
EVERYWHERE = {"inherit", "initial", "unset", "revert", "transparent", "currentcolor"}
LINES = {"solid", "dashed", "dotted", "double", "groove", "ridge", "inset", "outset", "none",
         "hidden", "auto", "thin", "medium", "thick"}
LAYERS = {"no-repeat", "repeat", "repeat-x", "repeat-y", "round", "space", "center", "top", "bottom",
          "left", "right", "cover", "contain", "auto", "none", "scroll", "fixed", "local",
          "border-box", "padding-box", "content-box", "text"}
# How many values fit, and which words.
SHAPES = [
    (re.compile(r"^(color|background-color|accent-color|caret-color|outline-color|fill|stroke"
                r"|-webkit-text-fill-color|text-decoration-color|border-(top|right|bottom|left)-color)$"),
     1, {"none", "auto"}),
    (re.compile(r"^border-color$"), 4, set()),
    (re.compile(r"^(border(-(top|right|bottom|left))?|outline)$"), 3, LINES),
    (re.compile(r"^background(-image)?$"), None, LAYERS),
    (re.compile(r"^(box|text)-shadow$"), None, {"inset", "none"}),
    (re.compile(r"^(padding|margin)$|^border-radius$"), 4, {"auto"}),
    (re.compile(r"^gap$"), 2, {"normal"}),
    (re.compile(r"^((padding|margin)-.*|(row|column)-gap|border-.*-radius)$"), 2, {"auto", "normal"}),
    (re.compile(r"^(font-size|letter-spacing|opacity)$"), 1, {"normal"}),
]

SPACE_PROPS = re.compile(r"^(padding|margin)(-(top|right|bottom|left))?$|^(row-|column-)?gap$")
RADIUS_PROPS = re.compile(r"^border(-(top|bottom)-(left|right))?-radius$")
SIDE = re.compile(r"^border-(top|right|bottom|left)(-color)?$")

# What a variable of the old :root block becomes there. Uses of it that keep the old name follow.
ALIAS = {
    "--ink": "text", "--ink-soft": "text-soft", "--ink-faint": "text-faint", "--paper": "ground",
    "--surface": "panel", "--line": "divider", "--line-soft": "divider-soft",
    "--accent": "action-line", "--accent-ink": "action-text-low", "--accent-wash": "action-fill",
    "--good": "good-strong", "--warning-color": "warn-strong", "--danger-color": "danger-strong",
    "--r-lg": "corner-large", "--r-md": "corner-medium", "--r-sm": "corner-small",
    "--shadow-card": "raise-panel", "--glass-shadow": "raise-over", "--ease": "curve",
    "--bombe-overlay-idle-alpha": "machine-veil",
    "--bombe-overlay-run-alpha": "machine-veil-running",
    "--page-tint": "page-tint", "--rail-tint": "side-tint", "--glass-bg": "panel",
    "--glass-border": "panel-line",
}
# Old variables that mean several things. A use of one is split by what the place is for.
SPLIT = {"--surface", "--line", "--accent", "--accent-ink", "--accent-wash", "--good",
         "--warning-color", "--danger-color"}


class Problem(Exception):
    pass


# Reading CSS --------------------------------------------------------------------------------

def blank(text):
    """The text with comments as spaces, so every offset stays the same."""
    return re.sub(r"/\*.*?\*/", lambda m: re.sub(r"[^\n]", " ", m[0]), text, flags=re.S)


def readable(value):
    """The value with quoted text and addresses as spaces: nothing in them is a value of ours."""
    value = re.sub(r"\"(?:[^\"\\]|\\.)*\"|'(?:[^'\\]|\\.)*'", lambda m: " " * len(m[0]), value)
    return re.sub(r"(?i)(url\()([^)]*)\)", lambda m: m[1] + " " * len(m[2]) + ")", value)


def doubtful(prop, value):
    """Why the browser may be ignoring this declaration today, or None."""
    value = re.sub(r"\s*!\s*important$", "", readable(value).strip())
    for props, most, words in SHAPES:
        if not props.match(prop):
            continue
        flat, inner = value, None
        while flat != inner:
            inner, flat = flat, re.sub(r"[\w-]*\([^()]*\)", "0", flat)
        if "(" in flat or ")" in flat:
            return "a bracket is missing"
        parts = [p for p in re.split(r"[\s,/]+", flat) if p]
        for p in parts:
            known = p.lower() in words | EVERYWHERE | NAMED_COLORS
            if not known and not re.fullmatch(r"[-+]?[\d.]+(%|[a-zA-Z]+)?|" + COLOR.pattern, p):
                return f"{p!r} does not belong there"
        if most and len(parts) > most:
            return f"{len(parts)} values where {most} fit"
    return None


class Decl:
    def __init__(self, selector, prop, start, value, at_rule, rule):
        self.selector, self.prop, self.start, self.value = selector, prop, start, value
        self.at_rule, self.rule = at_rule, rule


def parse(css):
    """Every declaration with its offset. `rule` counts rules, so two files can be compared."""
    text = blank(css)
    out, stack, begin, rule = [], [], 0, 0
    depth, quote, i = 0, None, 0

    def flush(end):
        part = text[begin:end]
        if not stack or ":" not in part:
            return
        head = part.index(":")
        prop, raw = part[:head].strip(), part[head + 1:]
        value = raw.strip()
        if prop and value:
            start = begin + head + 1 + (len(raw) - len(raw.lstrip()))
            at_rule = " ".join(s for s, _ in stack[:-1])
            out.append(Decl(stack[-1][0], prop, start, value, at_rule, stack[-1][1]))

    while i < len(text):
        c = text[i]
        if quote:
            if c == "\\":
                i += 1
            elif c == quote:
                quote = None
        elif c in "\"'":
            quote = c
        elif c == "(":
            depth += 1
        elif c == ")":
            depth -= 1
        elif depth == 0 and c == "{":
            rule += 1
            stack.append((" ".join(text[begin:i].split()), rule))
            begin = i + 1
        elif depth == 0 and c in ";}":
            flush(i)
            begin = i + 1
            if c == "}":
                if not stack:
                    raise Problem(f"a closing bracket too many near: {text[max(0, i - 60):i]!r}")
                stack.pop()
        i += 1
    if stack or depth or quote:
        raise Problem("the stylesheet ends inside a rule, a bracket or a quote")
    return out


def split_css(source):
    """The stylesheet inside a style.rs, or the whole text when it is plain CSS."""
    at = source.find('r#"')
    if at < 0:
        return "", source, ""
    end = source.index('"#', at + 3)
    return source[:at + 3], source[at + 3:end], source[end:]


def without_block(css):
    at = css.find(START)
    if at < 0:
        return css
    return css[:at] + css[css.index(END, at) + len(END):].lstrip("\n")


def root_variables(decls):
    return {d.prop: d.value for d in decls
            if d.selector == ":root" and not d.at_rule and d.prop.startswith("--")}


def set_elsewhere(decls):
    """Where a variable of the plain :root rule also gets a value under some condition. There its
    uses mean something else, so writing the :root value out would say the wrong thing. The table
    library's own names are left alone, so theirs do no harm."""
    known = root_variables(decls)
    return [f"{d.at_rule + ' ' if d.at_rule else ''}{d.selector} {{ {d.prop}: {d.value} }}" for d in decls
            if d.prop in known and not d.prop.startswith("--chorale-")
            and (d.selector != ":root" or d.at_rule)]


def written_out(value, variables, seen=()):
    """The value with every known variable replaced by what it holds."""
    def put(m):
        name, instead = m[1], m[2] and value[m.start(2):m.end(2)]
        if name not in variables or name in seen:
            # Set on an element or nowhere: what stands behind the comma may be a shared value.
            return value[m.start():m.end()] if instead is None else f"var({name}, {written_out(instead, variables, seen)})"
        return written_out(variables[name], variables, seen + (name,))
    out, at = [], 0
    for m in VAR.finditer(readable(value)):
        out += [value[at:m.start()], put(m)]
        at = m.end()
    return "".join(out) + value[at:]


def number(text):
    n = float(text)
    return str(int(n)) if n == int(n) else repr(n)


def canonical(value):
    """One spelling for one value."""
    parts = re.split(r"(\"[^\"]*\"|'[^']*')", " ".join(value.split()))
    for i in range(0, len(parts), 2):
        p = parts[i].lower()
        p = re.sub(r"#([0-9a-f]{3,4})\b", lambda m: "#" + "".join(c * 2 for c in m[1]), p)
        p = re.sub(r"(#[0-9a-f]{6})ff\b", r"\1", p)
        p = re.sub(r"(?<![\w#.])-?\d*\.?\d+(?![\w]*\()", lambda m: number(m[0]), p)
        p = re.sub(r"\s*([,()])\s*", r"\1", p)
        parts[i] = p
    return "".join(parts).strip()


# What a colour means -------------------------------------------------------------------------

def rgba(text):
    """Red, green, blue and opacity, or None for a spelling this script does not read."""
    text = canonical(text)
    if "var(" in text or "%" in text:
        return None
    if text.startswith("#"):
        h = text[1:]
        if len(h) not in (6, 8):
            return None
        a = int(h[6:8], 16) / 255 if len(h) == 8 else 1.0
        return tuple(int(h[i:i + 2], 16) / 255 for i in (0, 2, 4)) + (a,)
    nums = re.findall(r"[\d.]+", text)
    if len(nums) not in (3, 4):
        return None
    return tuple(float(n) / 255 for n in nums[:3]) + (float(nums[3]) if len(nums) == 4 else 1.0,)


def meaning(text):
    """(what the hue says, lightness, opacity)"""
    r, g, b, a = rgba(text)
    h, light, s = colorsys.rgb_to_hls(r, g, b)
    h *= 360
    if max(r, g, b) - min(r, g, b) < 0.09 or s < 0.16:
        kind = "neutral"
    elif h >= 340 or h < 12:
        kind = "danger"
    elif h < 70:
        kind = "warn"
    elif h < 170:
        kind = "good"
    elif h < 236:
        kind = "info"
    else:
        kind = "question"
    return kind, light, a


class Place:
    """What a declaration is about, read from its rule."""

    def __init__(self, decl, rule_text):
        first = decl.selector.split(",")[0].strip()
        bare = re.sub(r":not\([^)]*\)", "", first)
        last = re.split(r"[\s>+~]+", bare)[-1]
        self.prop = decl.prop
        self.control = bool(CONTROL.search(last))
        self.field = bool(FIELD.search(last))
        self.upper = "uppercase" in rule_text
        # A thin line drawn as an element of its own, like the one under a tab.
        self.bar = bool(re.search(r"(?<![\w-])(height|width)\s*:\s*[1-6]px", rule_text))
        self.fixed = bool(re.search(r"position\s*:\s*fixed", rule_text))
        self.table_head = bool(re.search(r"\bth\b", bare))
        if FOCUS.search(bare):
            self.state = "focus"
        elif SELECTED.search(bare):
            self.state = "selected"
        elif ":hover" in bare:
            self.state = "hover"
        else:
            self.state = "rest"

    def role(self, value, at):
        p = self.prop
        if p in ("color", "-webkit-text-fill-color", "text-decoration", "text-decoration-color", "fill"):
            return "text"
        if p.startswith("background"):
            return "side" if self.bar and self.state == "selected" else "fill"
        if p in ("border", "border-color", "outline", "outline-color", "stroke"):
            return "outline"
        if SIDE.match(p) or p.startswith("--"):
            return "side"
        if p in ("box-shadow", "text-shadow", "filter"):
            part = re.split(r",(?![^(]*\))", value[:at])[-1]
            if re.search(r"inset\s+(-?\d+px\s+0|0\s+-?\d+px)\s+0", part):
                return "side"
            return "ring"
        return "other"


def base_for_old_variable(name, place, role, sole, mixed):
    accent = name in ("--accent", "--accent-ink", "--accent-wash")
    # The second amber on something selected means the selection too.
    accent = accent or (name == "--warning-color" and place.state == "selected")
    wash, low = name == "--accent-wash", name == "--accent-ink"
    if name == "--surface":
        if place.control:
            return "control-quiet"
        return "panel" if sole else "panel-solid"
    if name == "--line":
        if role == "outline":
            return "field-line" if place.field else (
                "control-quiet-line" if place.control else "panel-line")
        return "divider"
    if mixed:
        return "action-text" if accent else ALIAS[name]
    if place.state == "focus" and (accent or name == "--warning-color"):
        if role == "ring" and wash:
            return "focus-ring"
        return "action-fill" if role == "fill" else "action-text" if role == "text" else "focus"
    if not accent:
        kind = ALIAS[name].split("-")[0]
        return f"{kind}-solid" if role == "fill" else f"{kind}-strong"
    if place.state == "hover":
        if role == "fill":
            return "hover-fill" if wash else "hover-action"
        return {"text": "hover-text", "outline": "hover-outline"}.get(role, "hover-edge")
    if place.state == "selected":
        if role == "fill":
            return ("selected-fill" if wash else "selected") if sole else "selected-low"
        # A ring all the way around is an outline too; the soft one is light and not a line.
        if role == "ring":
            return "selected-fill-low" if wash else "selected-outline"
        return {"text": "selected-ink", "outline": "selected-outline"}.get(role, "selected-edge")
    if role == "text":
        return "action-text-low" if low else "action-text"
    if role == "fill":
        return "action-fill" if wash else "action-low" if low else "action"
    if place.prop == "accent-color":
        return "action"
    return "action-fill" if wash else "action-line"


def base_for_colour(text, place, role, sole, mixed, rule_text):
    kind, light, alpha = meaning(text)
    if canonical(text) in OLD_ACCENT:
        return "action-line"
    if kind == "neutral":
        if role == "text":
            if light > 0.95:
                return "selected-text" if place.state == "selected" else "text-on-solid"
            if light > 0.6:
                return "text-soft"
            if light > 0.35:
                return "text-faint"
            return "text-on-solid" if "accent" in rule_text else "text"
        if alpha < 1 and light > 0.9:
            return "sheen"
        if alpha < 1 and light < 0.02:
            return "shade"
        if role == "fill":
            if alpha < 1 and light < 0.2:
                return "overlay-tint" if sole and place.fixed else "side-tint"
            if alpha < 1:
                return "badge-fill"
            if light > 0.6:
                return "panel-solid"
            if place.control:
                return "control" if light > 0.13 else "control-low"
            return "well" if light < 0.075 else "panel-solid"
        if role == "outline":
            return "control-line" if place.control or place.field else "panel-line"
        if role == "side":
            return "control-line" if place.control or place.field else "divider"
        return "shade"
    if mixed:
        return f"{kind}-strong" if kind in ("good", "warn", "danger") else kind
    if place.state == "focus" and kind in ("info", "warn") and role in ("outline", "ring", "side"):
        return "focus-ring" if alpha < 1 else "focus"
    if kind == "warn" and place.state == "selected":
        if role == "fill":
            if alpha == 1:
                return "selected" if sole else "selected-low"
            return "selected-fill" if sole else "selected-fill-low"
        return {"text": "selected-ink", "outline": "selected-outline", "side": "selected-edge"}.get(
            role, "selected-fill-low")
    if kind == "warn" and place.control and role != "text" and alpha == 1:
        return "hover-action" if place.state == "hover" else "action-low"
    if role == "text":
        return kind
    if role == "fill":
        solid = alpha == 1 and 0.2 <= light <= 0.8
        return f"{kind}-solid" if solid and kind != "question" else f"{kind}-fill"
    if role == "ring" and alpha < 1:
        return "action-fill" if kind == "warn" else f"{kind}-fill"
    if role == "side" and kind in ("good", "warn", "danger"):
        return f"{kind}-strong"
    return f"{kind}-line"


# Naming --------------------------------------------------------------------------------------

class Names:
    """Which name a value gets, and the near duplicates found on the way."""

    def __init__(self, data):
        self.values = {v["name"]: v for v in data["values"]}
        self.today = {n: canonical(v["today"]) for n, v in self.values.items()}
        self.near = {(n["of"], canonical(n["today"])): n["name"] for n in data["near"]}
        self.near_text = {n["name"]: n["today"] for n in data["near"]}
        self.used_near, self.new, self.uses = set(), {}, Counter()
        self.from_rule = defaultdict(list)
        for v in data["values"]:
            if "rule" in v["source"] and not v["name"].startswith("chorale-"):
                selector, prop = v["source"]["rule"]
                self.from_rule[(selector, prop)].append(v["name"])

    def explicit(self, decl, value):
        """The value table says itself that this very place is one of its values."""
        for selector in [decl.selector] + [s.strip() for s in decl.selector.split(",")]:
            for name in self.from_rule.get((selector, decl.prop), []):
                if self.today[name] == canonical(value):
                    return name
        return None

    def name(self, base, value):
        as_written = " ".join(value.split())
        value = canonical(value)
        if self.today[base] == value:
            name = base
        elif (base, value) in self.near:
            name = self.near[(base, value)]
            self.used_near.add(name)
        elif (base, value) in self.new:
            name = self.new[(base, value)]
        else:
            taken = set(self.near.values()) | set(self.new.values())
            n = 1
            while f"{base}-near-{n}" in taken:
                n += 1
            name = self.new[(base, value)] = f"{base}-near-{n}"
            # Font names keep their capitals; everything else reads the same in one spelling.
            self.near_text[name] = as_written if base.startswith("font-") else value
        self.uses[name] += 1
        return f"var(--cam-{name})"


def nearest(value, steps):
    return min(steps, key=lambda s: (abs(s[1] - value), s[1]))[0]


class Converter:
    def __init__(self, data, css):
        self.names = Names(data)
        self.variables = root_variables(parse(css))
        self.css = css = without_block(css)
        self.decls = parse(css)
        self.edits, self.fixed, self.doubts = [], Counter(), []
        text = blank(css)
        self.rule_text = defaultdict(str)
        for d in self.decls:
            self.rule_text[d.rule] += f"{d.prop}: {d.value}; "
        self.text = text
        by_kind = defaultdict(list)
        for v in data["values"]:
            if v["kind"] in ("Space", "TextSize"):
                by_kind[v["kind"]].append((v["name"], float(v["today"][:-2])))
        self.steps = by_kind

    def run(self):
        elsewhere = set_elsewhere(self.decls)
        if elsewhere:
            raise Problem("a variable of the :root rule is also set in another place, so one value "
                          "cannot stand for it. Give it a name of its own there:\n  " + "\n  ".join(elsewhere))
        self.already_named()
        for d in self.decls:
            if d.selector.startswith("@font-face") or d.prop == "content":
                continue
            if d.selector == ":root":
                self.root(d)
            elif d.prop.startswith("--chorale-"):
                # The rule that darkens the library's dark theme goes once the tables take the
                # shared values themselves.
                self.fixed["the table's own names outside :root"] += 1
            elif MACHINE.search(d.selector):
                self.fixed["the drawn machine"] += len(COLOR.findall(d.value))
            else:
                before = len(self.edits)
                self.declaration(d)
                why = doubtful(d.prop, d.value) if len(self.edits) > before else None
                if why:
                    self.doubts.append(f"{d.selector} {{ {d.prop}: {d.value} }}: {why}")
                self.left_alone(d)
        if self.doubts:
            raise Problem("the browser may be ignoring these today, and would not any more. Correct "
                          "or remove them first:\n  " + "\n  ".join(self.doubts))
        return self

    def left_alone(self, d):
        """What stays a fixed value although it is a colour, a length or a time."""
        value = readable(d.value)
        # As the browser reads them: numbers and colours in capitals mean the same.
        self.fixed["values in capitals"] += len(re.findall(r"\d(?:PX|EM|S|MS)\b|\bRGBA?\(|\bHSLA?\(", value))
        self.fixed["colours as hsl() and the like"] += len(
            re.findall(r"(?i)\b(?:hsla?|hwb|lab|lch|oklab|oklch|color)\(", value))
        if SPACE_PROPS.match(d.prop):
            self.fixed["negative margins"] += len(re.findall(r"(?<![\w.)])-\d*\.?\d+px", value))
        if re.search(r"\bcalc\(", value) and PX.search(value):
            self.fixed["lengths in calc()"] += 1
        if re.match(r"(.*color|background.*|border.*|outline|fill|stroke|.*shadow|filter)$", d.prop):
            words = re.findall(r"(?<![\w.#-])[a-zA-Z]+(?![\w(-])", re.sub(r"var\(--[\w-]+", "", value))
            self.fixed["colours by name"] += sum(w.lower() in NAMED_COLORS for w in words)

    def already_named(self):
        """In a converted file the names stand there already."""
        near = set(self.names.near.values())
        for name in re.findall(r"var\(--cam-([\w-]+)\)", self.text):
            if name in near:
                self.names.used_near.add(name)
            elif name not in self.names.values:
                raise Problem(f"--cam-{name} is used in the stylesheet, but no value has that name")
            self.names.uses[name] += 1

    def put(self, d, start, end, new):
        if d.value[start:end] != new:
            self.edits.append((d.start + start, d.start + end, new))

    def root(self, d):
        name = ALIAS.get(d.prop)
        if name and not d.value.startswith("var(--cam-"):
            value = written_out(d.value, self.variables)
            self.put(d, 0, len(d.value), self.names.name(name, value))

    def declaration(self, d):
        value, prop = d.value, d.prop
        important = re.search(r"\s*!\s*important$", value)
        whole = value[:important.start()] if important else value
        place = Place(d, self.rule_text[d.rule])
        if prop.startswith("--cam-"):
            return
        if prop in ("box-shadow", "text-shadow") and self.whole_shadow(d, whole, place):
            return
        if prop == "opacity":
            name = self.names.explicit(d, whole)
            if name:
                self.put(d, 0, len(whole), self.names.name(name, whole))
        elif prop == "font-family":
            self.font(d, whole)
        elif prop == "font-size":
            self.lengths(d, PX, lambda n: nearest(n, self.steps["TextSize"]))
        elif SPACE_PROPS.match(prop) and "calc(" not in value:
            self.lengths(d, PX, lambda n: nearest(n, self.steps["Space"]))
        elif RADIUS_PROPS.match(prop) and "calc(" not in value:
            self.lengths(d, PX, lambda n: "corner-small" if n <= 6 else "corner-medium" if n <= 10
                         else "corner-large" if n < 99 else "corner-pill")
        elif prop == "letter-spacing":
            self.tracking(d, place)
        elif prop == "text-transform" and canonical(whole) == "uppercase":
            self.put(d, 0, len(whole), self.names.name("label-case", whole))
        elif prop in ("transition", "transition-duration"):
            self.times(d)
        elif prop.startswith("animation"):
            self.fixed["animations by name"] += 1
        else:
            self.colours(d, whole, place)

    def lengths(self, d, pattern, base):
        for m in pattern.finditer(readable(d.value)):
            if float(m[1]) != 0:
                self.put(d, m.start(), m.end(), self.names.name(base(float(m[1])), m[0]))

    def tracking(self, d, place):
        m = EM.search(d.value)
        if m and float(m[1]) != 0:
            base = ("heading-spacing" if float(m[1]) < 0 else "table-head-spacing" if place.table_head
                    else "label-spacing" if place.upper else "control-spacing")
            self.put(d, m.start(), m.end(), self.names.name(base, m[0]))

    def times(self, d):
        for m in TIME.finditer(d.value):
            seconds = float(m[1]) / (1000 if m[2] == "ms" else 1)
            if seconds:
                base = "time-touch" if seconds <= .16 else "time-hover" if seconds <= .35 else "time-move"
                self.put(d, m.start(), m.end(), self.names.name(base, m[0]))

    def font(self, d, whole):
        c = canonical(whole)
        if whole.startswith("var(") or c in ("inherit", "monospace"):
            return
        base = ("font-title" if c == self.names.today["font-title"]
                else "font-code" if "monospace" in c else "font-text")
        self.put(d, 0, len(whole), self.names.name(base, whole))

    def whole_shadow(self, d, whole, place):
        """A shadow of only black and white is one value: it says how far something stands out."""
        found = COLOR.findall(whole)
        if not found or VAR.search(whole):
            return False
        if any(not rgba(c) or meaning(c)[0] != "neutral" or meaning(c)[2] == 1 for c in found):
            return False
        if d.prop == "text-shadow":
            base = "glow-button"
        elif all(p.strip().startswith("inset") for p in re.split(r",(?![^(]*\))", whole)):
            base = "sink-field"
        elif ":active" in d.selector:
            base = "raise-pressed"
        else:
            blur = max([float(m[1]) for m in re.finditer(r"-?[\d.]+(?:px)?\s+-?[\d.]+(?:px)?\s+([\d.]+)px", whole)] or [0])
            base = "raise-control" if blur <= 16 else "raise-panel" if blur <= 30 else "raise-over"
        name = self.names.explicit(d, whole)
        self.put(d, 0, len(whole), self.names.name(name or base, whole))
        return True

    def colours(self, d, whole, place):
        # A whole shading that has a name goes as one: its ends alone would say less.
        name = self.names.explicit(d, whole)
        if name and self.names.values[name]["kind"] == "Paint":
            self.put(d, 0, len(whole), self.names.name(name, whole))
            return
        seen = readable(whole)
        # A colour behind the comma of a variable that is set is never used, and goes with it.
        old = [(m.start(), m.end(), m[1]) for m in VAR.finditer(seen)
               if m[1] in SPLIT and m[1] in self.variables]
        found = [(m.start(), m.end(), None) for m in COLOR.finditer(seen)
                 if not any(a <= m.start() < b for a, b, _ in old)]
        found += [v for v in old if not any(a <= v[0] < b for a, b, _ in found)]
        for start, end, old in found:
            text = whole[start:end]
            value = written_out(text, self.variables)
            if not old and not rgba(value):
                self.fixed["colours in a spelling it does not read"] += 1
                continue
            sole = d.prop == "background" and canonical(whole) == canonical(text)
            mixed = "color-mix(" in whole[:start]
            role = place.role(whole, start)
            name = self.names.explicit(d, value)
            if name and self.names.values[name]["kind"] == "Paint" and not sole:
                name = None
            if not name and old:
                name = base_for_old_variable(old, place, role, sole, mixed)
            elif not name:
                name = base_for_colour(value, place, role, sole, mixed, self.rule_text[d.rule])
            self.put(d, start, end, self.names.name(name, value))

    def converted(self):
        out, at = [], 0
        for start, end, new in sorted(self.edits):
            out += [self.css[at:start], new]
            at = end
        return "".join(out) + self.css[at:]


# The check -----------------------------------------------------------------------------------

def differences(old_css, new_css):
    """Every declaration that does not say the same in both, with all variables written out."""
    old_vars, new_vars = root_variables(parse(old_css)), root_variables(parse(new_css))
    old, new = parse(without_block(old_css)), parse(without_block(new_css))
    elsewhere = set_elsewhere(old) + set_elsewhere(new)
    if elsewhere:
        return [f"cannot be compared, a variable of :root is set in another place: {e}" for e in elsewhere]
    if len(old) != len(new):
        return [f"{len(old)} declarations before, {len(new)} after"]
    wrong = []
    for a, b in zip(old, new):
        before = canonical(written_out(a.value, old_vars))
        after = canonical(written_out(b.value, new_vars))
        if (a.at_rule, a.selector, a.prop, before) != (b.at_rule, b.selector, b.prop, after):
            wrong.append(f"{a.selector} {{ {a.prop}: {before} }} became {b.prop}: {after}")
        elif a.value != b.value and doubtful(a.prop, a.value):
            wrong.append(f"{a.selector} {{ {a.prop}: {a.value} }} may be ignored today and would not "
                         f"be after: {doubtful(a.prop, a.value)}")
    unknown = {n for d in new for n in re.findall(r"var\((--cam-[\w-]+)", d.value)} - new_vars.keys()
    wrong += [f"{name} is used but has no value" for name in sorted(unknown)]
    return wrong


def checksum(rows):
    """FNV-1a over the rows, so that a test of ui-core notices a change by hand."""
    total = 0xCBF29CE484222325
    for byte in "".join(f"{name}|{base}|{value}\n" for name, base, value in rows).encode():
        total = (total ^ byte) * 0x100000001B3 % 2**64
    return total


def near_file(names):
    rows = [(names.near[k], k[0], names.near_text[names.near[k]]) for k in names.near
            if names.near[k] in names.used_near]
    rows += [(name, base, names.near_text[name]) for (base, _), name in names.new.items()]
    order = list(names.values)
    rows.sort(key=lambda r: (order.index(r[1]), int(r[0].rsplit("-", 1)[1])))
    out = ["//! The near duplicates in `style.rs`, each with the named value it belongs to.",
           "//!",
           "//! Written by `scripts/theme-convert.py names --write`. Do not edit by hand.",
           "",
           "use super::Near;",
           "",
           "/// Over every row, so that a change by hand is noticed.",
           "#[cfg(test)]",
           f"pub const CHECKSUM: u64 = 0x{checksum(rows):016x};",
           "",
           "const fn near(name: &'static str, of: &'static str, today: &'static str) -> Near {",
           "    Near { name, of, today }",
           "}",
           "",
           "#[rustfmt::skip] // one near duplicate to a line",
           "pub const NEAR: &[Near] = &["]
    for name, base, value in rows:
        out.append(f"    near({json.dumps(name)}, {json.dumps(base)}, {json.dumps(value)}),")
    return "\n".join(out + ["];", ""])


def today_block(data, near_rows):
    lines = [START, ":root {"]
    # The names of the table library stay where they are: their place decides who wins.
    for v in data["values"]:
        if v["css"].startswith("--cam-"):
            lines.append(f"  {v['css']}: {v['today']};")
    for name, value in near_rows:
        lines.append(f"  --cam-{name}: {value};")
    return "\n".join(lines + ["}", END])


# The list ------------------------------------------------------------------------------------

def survey(css, names):
    """Counts of what style.rs has, before any name is given."""
    kinds = defaultdict(Counter)
    variables = root_variables(parse(css))
    for d in parse(css):
        v, p = d.value, d.prop
        for m in COLOR.finditer(readable(v)):
            kinds["Colours"][canonical(written_out(m[0], variables))] += 1
        if p == "font-size":
            kinds["Text sizes"].update(number(m[1]) + "px" for m in PX.finditer(v))
        elif SPACE_PROPS.match(p):
            kinds["Spacing"].update(number(m[1]) + "px" for m in PX.finditer(v) if float(m[1]))
        elif RADIUS_PROPS.match(p):
            kinds["Corners"].update(canonical(m) for m in re.findall(r"[\d.]+(?:px|%)", v))
        elif p in ("box-shadow", "text-shadow"):
            kinds["Shadows"][canonical(v)] += 1
        elif p.startswith(("transition", "animation")):
            kinds["Durations"].update(
                number(float(m[1]) / (1000 if m[2] == "ms" else 1)) + "s" for m in TIME.finditer(v))
        elif p == "letter-spacing":
            kinds["Letter spacing"][canonical(v)] += 1
        elif p == "font-family":
            kinds["Font lists"][canonical(v)] += 1
    return kinds


def print_list(converter, css):
    names = converter.names
    kinds = survey(without_block(css), names)
    print("| What | Different values | Uses |\n|---|---:|---:|")
    for title, found in kinds.items():
        print(f"| {title} | {len(found)} | {sum(found.values())} |")
    base_of = {name: base for (base, _), name in list(names.near.items()) + list(names.new.items())}
    text_of = {name: value for (_, value), name in list(names.near.items()) + list(names.new.items())}
    near = defaultdict(list)
    for name, count in names.uses.items():
        if name in base_of:
            near[base_of[name]].append((count, text_of[name]))
    group = None
    for v in names.values.values():
        if v["group"] != group:
            group = v["group"]
            print(f"\n### {group}\n\n| Name | What it is for | Today | Uses | Near duplicates, with uses |")
            print("|---|---|---|---:|---|")
        close = ", ".join(f"`{t}` {c}" for c, t in sorted(near[v["name"]], key=lambda x: (-x[0], x[1])))
        print(f"| `{v['name']}` | {v['what']} | `{v['today']}` | {names.uses[v['name']]} | {close} |")
    print("\n### Every value as it stands in the file")
    for title, found in kinds.items():
        cells = ", ".join(f"`{v}` {n}" for v, n in sorted(found.items(), key=lambda x: (-x[1], x[0])))
        print(f"\n**{title}:** {cells}")


# Commands ------------------------------------------------------------------------------------

def load_values(path):
    if path:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    run = subprocess.run(
        ["cargo", "run", "-q", "-p", "camerata-ui-core", "--example", "theme_values", "--", "json"],
        cwd=ROOT, stdout=subprocess.PIPE, check=False)
    if run.returncode:
        raise Problem("the shared values could not be read: cargo run failed")
    return json.loads(run.stdout)


def read(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


def write(path, text):
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


def command_convert(args, data, source):
    before, css, after = split_css(source)
    converter = Converter(data, css).run()
    if converter.names.new:
        missing = "\n".join(f"  {value}  (would be {name})"
                            for (_, value), name in converter.names.new.items())
        raise Problem("these values have no name yet. Run `names --write`, look at them, and run "
                      f"`cargo test -p camerata-ui-core theme_values`:\n{missing}")
    block = today_block(data, [(n["name"], n["today"]) for n in data["near"]])
    result = f"\n{block}\n{converter.converted().lstrip(chr(10))}"
    wrong = differences(css, result)
    if wrong:
        raise Problem("the result does not say the same, so nothing was written:\n  "
                      + "\n  ".join(wrong[:40]))
    write(args.style if args.in_place else args.out, before + result + after)
    print(f"{len(converter.edits)} places changed, {sum(converter.names.uses.values())} uses of "
          f"{len(converter.names.uses)} shared values. Every declaration says the same as before.")
    for what, count in converter.fixed.items():
        if count:
            print(f"left as it is: {what}, {count}")


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--style", default=STYLE)
    parser.add_argument("--values")
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("list")
    commands.add_parser("left")
    names = commands.add_parser("names")
    names.add_argument("--write", action="store_true")
    names.add_argument("--near", default=NEAR)
    convert = commands.add_parser("convert")
    target = convert.add_mutually_exclusive_group(required=True)
    target.add_argument("--out")
    target.add_argument("--in-place", action="store_true")
    check = commands.add_parser("check")
    check.add_argument("old")
    check.add_argument("new")
    args = parser.parse_args(argv)

    if args.command == "check":
        wrong = differences(split_css(read(args.old))[1], split_css(read(args.new))[1])
        print("\n".join(wrong) if wrong else "Every declaration says the same.")
        return 1 if wrong else 0
    data, source = load_values(args.values), read(args.style)
    if args.command == "convert":
        command_convert(args, data, source)
        return 0
    css = split_css(source)[1]
    converter = Converter(data, css).run()
    if args.command == "left":
        for start, end, new in sorted(converter.edits):
            print(f"{converter.css[start:end]}  should be {new}")
        print(f"{len(converter.edits)} places left to convert")
        return 1 if converter.edits else 0
    if args.command == "list":
        print_list(converter, css)
    else:
        text = near_file(converter.names)
        gone = len(set(converter.names.near.values()) - converter.names.used_near)
        print(f"{len(converter.names.new)} new, {len(converter.names.used_near)} kept, {gone} no longer used",
              file=sys.stderr)
        if args.write:
            write(args.near, text)
        else:
            print(text, end="")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except Problem as problem:
        print(f"theme-convert: {problem}", file=sys.stderr)
        sys.exit(1)
