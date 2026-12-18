#!/usr/bin/env python3
"""Check a `check:script` story's pull request against the PO's check-spec (#1266, epic #1265).

Runs in a checkout that holds the PR's head commit and its base commit. Every check prints one
line, `PASS <name>` or `FAIL <name>: <reason>`, and the script exits 0 only when all seven pass:
spec-trust, scope, tests, red-first, nothing-weakened, docs and writing. The spec is the one
`toml check-spec` block in the issue body; the PO's separate comment holds its SHA-256.
`gh` is the only network tool. Python 3.11 or newer, standard library only, like
scripts/red-first.py; scripts/story-check.sh checks the version before it runs this file.
"""

import datetime
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import tomllib
import xml.etree.ElementTree as ET
from pathlib import Path

SPEC_RE = re.compile(r"^```toml check-spec[ \t]*\n(.*?)^```[ \t]*$", re.DOTALL | re.MULTILINE)
TEST_NAME_RE = re.compile(r"^[A-Za-z0-9_]+(::[A-Za-z0-9_]+)*$")
IDENT_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")
HASH_LINE_RE = re.compile(r"^check-spec sha256:[ \t]+([0-9a-fA-F]{64})[ \t]*$")
HASH_PREFIX = "check-spec sha256:"
SHA_RE = re.compile(r"^[0-9a-f]{40}$")
REF_RE = re.compile(r"^[A-Za-z0-9._/-]+$")
KEYS = {"paths", "new_tests", "must_still_pass", "red_first", "mutant", "docs_required"}
ASSERT_RE = re.compile(r"^(?:debug_)?assert(?:_[a-z0-9_]+)?$")


class Refusal(Exception):
    pass


def run(cmd, cwd=None, check=True):
    done = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)
    if check and done.returncode != 0:
        detail = (done.stderr or done.stdout or "").strip().splitlines()
        raise Refusal("%s failed: %s" % (cmd[0], detail[-1][:200] if detail else "no output"))
    return done


def gh_json(args):
    done = run(["gh"] + args)
    try:
        return json.loads(done.stdout)
    except json.JSONDecodeError:
        raise Refusal("gh %s returned invalid JSON" % " ".join(args[:2]))


def git(args, check=True):
    return run(["git"] + args, check=check)


def one_line(text, limit=400):
    text = " ".join(str(text).split())
    return text if len(text) <= limit else text[:limit] + "..."


def error_text(error):
    return one_line(str(error) or error.__class__.__name__)


def check_repo_path(path):
    parts = path.split("/")
    if path.startswith("/") or ".." in parts or "" in parts or "\\" in path:
        raise Refusal("%r is not a plain path inside the repository" % path)
    if parts[0] in (".git", ".github"):
        raise Refusal("%r is under %s, which a mutant may not touch" % (path, parts[0]))


def extract_spec(body):
    found = SPEC_RE.findall((body or "").replace("\r\n", "\n"))
    if len(found) != 1:
        raise Refusal("the issue body must hold exactly one `toml check-spec` block, it holds %d" % len(found))
    return found[0]


def parse_spec(text):
    try:
        spec = tomllib.loads(text)
    except tomllib.TOMLDecodeError as error:
        raise Refusal("the check-spec block is not valid TOML: %s" % error)
    unknown = sorted(set(spec) - KEYS)
    if unknown:
        raise Refusal("the check-spec block has unknown keys: %s" % ", ".join(unknown))
    for key in ("paths", "new_tests", "must_still_pass", "mutant"):
        spec.setdefault(key, [])
        if not isinstance(spec[key], list):
            raise Refusal("`%s` must be a list" % key)
    for key in ("paths", "new_tests", "must_still_pass"):
        for entry in spec[key]:
            if not isinstance(entry, str) or not entry:
                raise Refusal("`%s` entries must be non-empty strings" % key)
    for name in spec["new_tests"]:
        if not TEST_NAME_RE.match(name):
            raise Refusal("`new_tests` entry %r is not a test path of letters, digits, _ and ::" % (name,))
    for name in spec["must_still_pass"]:
        if not TEST_NAME_RE.match(name):
            raise Refusal("`must_still_pass` entry %r is not a test path of letters, digits, _ and ::" % (name,))
    if not isinstance(spec.get("docs_required", False), bool):
        raise Refusal("`docs_required` must be true or false")
    spec.setdefault("docs_required", False)
    if spec.get("red_first") not in ("base", "mutant"):
        raise Refusal('`red_first` must be "base" or "mutant"')
    if spec["red_first"] == "mutant":
        if not spec["mutant"]:
            raise Refusal('red_first = "mutant" needs at least one `mutant` entry')
        for item in spec["mutant"]:
            if not isinstance(item, dict) or set(item) != {"file", "find", "replace"}:
                raise Refusal("each `mutant` entry is exactly { file, find, replace }")
            if not all(isinstance(item[k], str) for k in item) or not item["find"]:
                raise Refusal("each `mutant` entry needs strings, and a non-empty `find`")
            check_repo_path(item["file"])
    if not spec["new_tests"]:
        raise Refusal("`new_tests` is empty: there is nothing to prove red first")
    return spec


def fetch_comments(repo, issue):
    owner, name = repo.split("/", 1)
    base_query = (
        "query($owner: String!, $name: String!, $number: Int!%s) {"
        " repository(owner: $owner, name: $name) { issue(number: $number) {"
        " comments(first: 100%s) { nodes { body createdAt lastEditedAt"
        " userContentEdits(first: 1) { totalCount } }"
        " pageInfo { hasNextPage endCursor } } } } }"
    )
    comments = []
    cursor = None
    while True:
        if cursor is None:
            query = base_query % ("", "")
            args = ["api", "graphql", "-f", "query=" + query, "-f", "owner=" + owner,
                    "-f", "name=" + name, "-F", "number=" + str(issue)]
        else:
            query = base_query % (", $cursor: String!", ", after: $cursor")
            args = ["api", "graphql", "-f", "query=" + query, "-f", "owner=" + owner,
                    "-f", "name=" + name, "-F", "number=" + str(issue), "-f", "cursor=" + cursor]
        data = gh_json(args)
        if data.get("errors"):
            raise Refusal("GraphQL refused the comment query: %s" % one_line(data["errors"][0].get("message", "")))
        try:
            node = data["data"]["repository"]["issue"]["comments"]
        except (KeyError, TypeError):
            raise Refusal("the comment query returned no issue comments")
        comments.extend(node.get("nodes") or [])
        page = node.get("pageInfo") or {}
        if not page.get("hasNextPage"):
            return comments
        cursor = page.get("endCursor")
        if not cursor:
            raise Refusal("the comment query says there is a next page but gives no cursor")


def parse_time(value, label):
    if not isinstance(value, str) or not value:
        raise Refusal("%s has no timestamp" % label)
    try:
        return datetime.datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError:
        raise Refusal("%s has an unreadable timestamp %r" % (label, value))


def check_spec_trust(pr, issue, repo, issue_number):
    if pr is None:
        raise Refusal("could not read the pull request")
    if issue is None:
        raise Refusal("could not read the issue")
    labels = [label.get("name") for label in (issue.get("labels") or []) if isinstance(label, dict)]
    if "check:script" not in labels:
        raise Refusal("the issue lacks the `check:script` label")
    spec_text = extract_spec(issue.get("body"))
    spec = parse_spec(spec_text)
    spec_hash = hashlib.sha256(spec_text.encode("utf-8")).hexdigest()
    comments = fetch_comments(repo, issue_number)
    markers = []
    for comment in comments:
        body = (comment.get("body") or "").replace("\r\n", "\n")
        first = body.split("\n", 1)[0]
        if first.startswith(HASH_PREFIX):
            markers.append((comment, first))
    if len(markers) == 0:
        raise Refusal("no `check-spec sha256:` comment was posted on the issue")
    if len(markers) > 1:
        raise Refusal("more than one `check-spec sha256:` comment was posted on the issue")
    comment, first = markers[0]
    match = HASH_LINE_RE.match(first)
    if not match:
        raise Refusal("the `check-spec sha256:` comment's first line is malformed: %s" % one_line(first))
    edited_known = ("lastEditedAt" in comment) or ("userContentEdits" in comment)
    if not edited_known:
        raise Refusal("could not tell whether the hash comment was edited")
    total = None
    if "userContentEdits" in comment:
        edits = comment.get("userContentEdits")
        total = edits.get("totalCount") if isinstance(edits, dict) else None
        if not isinstance(total, int):
            raise Refusal("could not tell how many edits the hash comment has")
    if comment.get("lastEditedAt") is not None or (total or 0) > 0:
        raise Refusal("the hash comment was edited")
    comment_time = parse_time(comment.get("createdAt"), "the hash comment")
    pr_time = parse_time(pr.get("createdAt"), "the pull request")
    if comment_time > pr_time:
        raise Refusal("the hash comment was posted after the PR was opened")
    if match.group(1).lower() != spec_hash:
        raise Refusal("the spec hash %s does not match the comment hash %s" % (spec_hash, match.group(1).lower()))
    return spec, spec_text, spec_hash


def glob_regex(pattern):
    out = ["^"]
    i = 0
    while i < len(pattern):
        c = pattern[i]
        if c == "*":
            if i + 1 < len(pattern) and pattern[i + 1] == "*":
                i += 2
                if i < len(pattern) and pattern[i] == "/":
                    out.append("(?:.*/)?")
                    i += 1
                else:
                    out.append(".*")
                continue
            out.append("[^/]*")
        elif c == "?":
            out.append("[^/]")
        elif c == "[":
            end = pattern.find("]", i + 1)
            if end == -1:
                out.append(re.escape(c))
            else:
                body = pattern[i + 1:end]
                if body.startswith("!"):
                    body = "^" + body[1:]
                out.append("[" + body.replace("\\", "\\\\") + "]")
                i = end
        else:
            out.append(re.escape(c))
        i += 1
    out.append("$")
    return re.compile("".join(out))


def check_scope(spec, changed):
    if spec is None:
        raise Refusal("no usable check-spec")
    globs = [glob_regex(pattern) for pattern in spec["paths"]]
    outside = [path for path in changed if not any(g.match(path) for g in globs)]
    if outside:
        raise Refusal("changed file outside `paths`: %s" % ", ".join(outside[:5]))
    return "every changed file matches a paths glob"


def rust_tokens(text):
    tokens = []
    i = 0
    n = len(text)
    while i < n:
        c = text[i]
        if c.isspace():
            i += 1
            continue
        if c == "/" and i + 1 < n and text[i + 1] == "/":
            i += 2
            while i < n and text[i] != "\n":
                i += 1
            continue
        if c == "/" and i + 1 < n and text[i + 1] == "*":
            depth = 1
            i += 2
            while i < n and depth:
                if text.startswith("/*", i):
                    depth += 1
                    i += 2
                elif text.startswith("*/", i):
                    depth -= 1
                    i += 2
                else:
                    i += 1
            continue
        if c in "bc" and i + 1 < n and text[i + 1] == "r":
            raw = i + 1
        else:
            raw = i if c == "r" else -1
        if raw >= 0:
            j = raw + 1
            hashes = 0
            while j < n and text[j] == "#":
                hashes += 1
                j += 1
            if j < n and text[j] == '"':
                closing = '"' + "#" * hashes
                end = text.find(closing, j + 1)
                i = n if end == -1 else end + len(closing)
                continue
        if c == '"' or (c in "bc" and i + 1 < n and text[i + 1] == '"'):
            j = i + (1 if c == '"' else 2)
            while j < n:
                if text[j] == "\\":
                    j += 2
                elif text[j] == '"':
                    j += 1
                    break
                else:
                    j += 1
            i = j
            continue
        if c == "'":
            if i + 2 < n and text[i + 1] != "\\" and text[i + 2] == "'":
                i += 3
                continue
            if i + 1 < n and text[i + 1] == "\\":
                j = i + 2
                while j < n and text[j] != "'":
                    j += 1
                i = min(n, j + 1)
                continue
            tokens.append("'")
            i += 1
            continue
        if c.isalpha() or c == "_":
            j = i + 1
            while j < n and (text[j].isalnum() or text[j] == "_"):
                j += 1
            tokens.append(text[i:j])
            i = j
            continue
        if c.isdigit():
            j = i + 1
            while j < n and (text[j].isalnum() or text[j] in "._"):
                j += 1
            i = j
            continue
        tokens.append(c)
        i += 1
    return tokens


def attr_path(inner):
    path = []
    i = 0
    while i < len(inner):
        token = inner[i]
        if IDENT_RE.match(token):
            path.append(token)
            i += 1
            if i + 1 < len(inner) and inner[i] == ":" and inner[i + 1] == ":":
                i += 2
                continue
        break
    return path


def attribute_is_ignore(inner):
    path = attr_path(inner)
    if "ignore" in path:
        return True
    if path and path[0] == "cfg_attr":
        depth = 0
        for token in inner:
            if token == "(":
                depth += 1
            elif token == ")":
                depth -= 1
            elif depth > 0 and token == "ignore":
                return True
    return False


def count_asserts(tokens):
    total = 0
    for i in range(len(tokens) - 1):
        if ASSERT_RE.match(tokens[i]) and tokens[i + 1] == "!":
            total += 1
    return total


def parse_functions(text):
    tokens = rust_tokens(text)
    stack = []
    pending_test = False
    pending_ignore = False
    functions = []
    i = 0

    def module_path():
        return [name for kind, name in stack if kind == "mod"]

    while i < len(tokens):
        token = tokens[i]
        if token == "#" and i + 1 < len(tokens) and tokens[i + 1] == "[":
            depth = 1
            j = i + 2
            while j < len(tokens) and depth:
                if tokens[j] == "[":
                    depth += 1
                elif tokens[j] == "]":
                    depth -= 1
                j += 1
            inner = tokens[i + 2:j - 1]
            path = attr_path(inner)
            if path and path[-1] in ("test", "rstest", "test_case"):
                pending_test = True
            if attribute_is_ignore(inner):
                pending_ignore = True
            i = j
            continue
        if token == "mod" and i + 1 < len(tokens):
            name = tokens[i + 1]
            j = i + 2
            while j < len(tokens) and tokens[j] in ("pub", "unsafe"):
                j += 1
            if j < len(tokens) and tokens[j] == "{":
                stack.append(("mod", name))
                pending_test = False
                pending_ignore = False
                i = j + 1
                continue
            if j < len(tokens) and tokens[j] == ";":
                pending_test = False
                pending_ignore = False
                i = j + 1
                continue
            i += 2
            continue
        if token == "fn" and i + 1 < len(tokens) and IDENT_RE.match(tokens[i + 1]):
            name = tokens[i + 1]
            j = i + 2
            paren = 0
            bracket = 0
            while j < len(tokens):
                if tokens[j] == "(":
                    paren += 1
                elif tokens[j] == ")":
                    paren -= 1
                elif tokens[j] == "[":
                    bracket += 1
                elif tokens[j] == "]":
                    bracket -= 1
                elif paren == 0 and bracket == 0 and tokens[j] in ("{", ";"):
                    break
                j += 1
            if j < len(tokens) and tokens[j] == "{":
                depth = 1
                k = j + 1
                while k < len(tokens) and depth:
                    if tokens[k] == "{":
                        depth += 1
                    elif tokens[k] == "}":
                        depth -= 1
                    k += 1
                body = tokens[j + 1:k - 1]
                functions.append({
                    "name": name,
                    "mods": module_path(),
                    "test": pending_test,
                    "ignore": pending_ignore,
                    "asserts": count_asserts(body),
                })
                i = k
            else:
                if pending_ignore:
                    functions.append({"name": name, "mods": module_path(), "test": pending_test,
                                      "ignore": True, "asserts": 0})
                i = j + 1
            pending_test = False
            pending_ignore = False
            continue
        if token == "{":
            stack.append(("other", None))
            pending_test = False
            pending_ignore = False
            i += 1
            continue
        if token == "}":
            if stack:
                stack.pop()
            pending_test = False
            pending_ignore = False
            i += 1
            continue
        if token == ";":
            pending_test = False
            pending_ignore = False
            i += 1
            continue
        if token in ("struct", "enum", "union", "impl", "trait", "type", "static", "use", "macro_rules"):
            pending_test = False
            pending_ignore = False
        i += 1
    return functions


def git_file(commit, path):
    done = git(["show", "%s:%s" % (commit, path)], check=False)
    return done.stdout if done.returncode == 0 else ""


def file_identity(path):
    parts = path.split("/")
    src_idx = parts.index("src") if "src" in parts else -1
    tests_idx = parts.index("tests") if "tests" in parts else -1
    if src_idx != -1 and (tests_idx == -1 or src_idx < tests_idx):
        after = parts[src_idx + 1:]
        if after and after[-1].endswith(".rs"):
            if after[-1] in ("lib.rs", "main.rs", "mod.rs"):
                mods = after[:-1]
            else:
                mods = after[:-1] + [after[-1][:-3]]
            return "lib", None, mods
    if tests_idx != -1:
        after = parts[tests_idx + 1:]
        if len(after) == 1 and after[0].endswith(".rs") and after[0] not in ("main.rs", "mod.rs"):
            return "integration", after[0][:-3], []
        if len(after) >= 2:
            binary = after[0]
            rest = after[1:]
            if rest[-1] in ("main.rs", "mod.rs"):
                mods = rest[:-1]
            elif rest[-1].endswith(".rs"):
                mods = rest[:-1] + [rest[-1][:-3]]
            else:
                mods = rest
            return "integration", binary, mods
    return "other", None, [path[:-3] if path.endswith(".rs") else path]


def test_identity(path, fn):
    kind, binary, file_mods = file_identity(path)
    parts = []
    if kind == "integration":
        parts.append(binary)
    parts.extend(file_mods)
    parts.extend(fn["mods"])
    parts.append(fn["name"])
    return parts


def test_exists_in_head(head, spec_name):
    fn_name = spec_name.split("::")[-1]
    pattern = r"(^|[^A-Za-z0-9_])fn[[:space:]]+" + fn_name + r"[[:space:]]*\("
    done = git(["grep", "-l", "-E", pattern, head, "--", "*.rs"], check=False)
    if done.returncode not in (0, 1):
        raise Refusal("git grep failed while looking for %s in the head" % spec_name)
    paths = []
    for line in done.stdout.split("\n"):
        if ":" in line:
            paths.append(line.split(":", 1)[1])
    if not paths:
        raise Refusal("test %s does not exist in the head" % spec_name)
    wanted = spec_name.split("::")
    matches = []
    for path in sorted(set(paths)):
        for fn in parse_functions(git_file(head, path)):
            if fn["name"] != fn_name or not fn["test"]:
                continue
            if test_identity(path, fn) == wanted:
                matches.append(path)
    if not matches:
        raise Refusal("test %s does not exist as a test function in the head" % spec_name)
    if len(matches) > 1:
        raise Refusal("test %s matches %d test functions in the head: %s"
                      % (spec_name, len(matches), ", ".join(matches[:5])))
    return matches[0]


def list_head_runs(repo, branch, head, label):
    done = run(["gh", "run", "list", "--repo", repo, "--branch", branch, "--json",
                "databaseId,headSha,status,conclusion,workflowName", "--limit", "100"], check=False)
    if done.returncode != 0:
        raise Refusal("missing %s: could not list runs for the head" % label)
    try:
        runs = json.loads(done.stdout or "[]")
    except json.JSONDecodeError:
        raise Refusal("missing %s: gh run list returned invalid JSON" % label)
    if not isinstance(runs, list):
        raise Refusal("missing %s: gh run list returned no run list" % label)
    at_head = []
    for item in runs:
        if not isinstance(item, dict):
            raise Refusal("missing %s: a run entry is not an object" % label)
        sha = item.get("headSha")
        if not isinstance(sha, str) or not SHA_RE.match(sha):
            raise Refusal("missing %s: a run has no headSha" % label)
        if sha == head:
            at_head.append(item)
    return at_head


def junit_matches(spec_name, classname, name):
    if name == spec_name:
        return True
    if "::" in spec_name:
        binary, rest = spec_name.split("::", 1)
        return name == rest and classname.split("::")[-1] == binary
    return False


def check_tests(spec, head, repo, branch):
    if spec is None:
        raise Refusal("no usable check-spec")
    names = list(dict.fromkeys(spec["new_tests"] + spec["must_still_pass"]))
    for name in names:
        test_exists_in_head(head, name)
    runs = list_head_runs(repo, branch, head, "CI test report")
    if not runs:
        raise Refusal("missing CI test report: no run for head %s" % head)
    for item in runs:
        if item.get("status") != "completed" or item.get("conclusion") != "success":
            raise Refusal("the %s run for head %s is %s (%s), not completed and success"
                          % (item.get("workflowName") or "unnamed", head,
                             item.get("status"), item.get("conclusion")))
    ci_runs = [item for item in runs if item.get("workflowName") == "CI"]
    if not ci_runs:
        raise Refusal("missing CI test report: no CI workflow run for head %s" % head)
    cases = []
    for run_info in ci_runs:
        run_id = run_info.get("databaseId")
        if not run_id:
            raise Refusal("missing CI test report: the CI run has no id")
        with tempfile.TemporaryDirectory() as folder:
            done = run(["gh", "run", "download", str(run_id), "--repo", repo, "--pattern", "junit-*",
                        "--dir", folder], check=False)
            if done.returncode != 0:
                raise Refusal("missing CI test report artifact for head %s" % head)
            xml_files = sorted(Path(folder).rglob("*.xml"))
            if not xml_files:
                raise Refusal("missing CI test report artifact for head %s: no JUnit file was downloaded" % head)
            for xml_path in xml_files:
                try:
                    root = ET.parse(xml_path).getroot()
                except ET.ParseError:
                    raise Refusal("the CI test report %s is not readable XML" % xml_path.name)
                for case in root.iter("testcase"):
                    failed = case.find("failure") is not None or case.find("error") is not None
                    skipped = (case.find("skipped") is not None
                               or case.get("status") in ("skipped", "notrun", "disabled"))
                    status = "skipped" if skipped else "fail" if failed else "pass"
                    cases.append((case.get("classname", ""), case.get("name", ""), status))
    problems = []
    for name in names:
        matched = [entry for entry in cases if junit_matches(name, entry[0], entry[1])]
        keys = sorted({(classname, case_name) for classname, case_name, _status in matched})
        if not keys:
            problems.append("%s is missing from the CI test report" % name)
        elif len(keys) > 1:
            problems.append("%s matches %d tests in the CI test report" % (name, len(keys)))
        elif any(status != "pass" for _classname, _case_name, status in matched):
            states = ", ".join(sorted({status for _classname, _case_name, status in matched if status != "pass"}))
            problems.append("%s did not pass in the CI test report: %s" % (name, states))
    if problems:
        raise Refusal("; ".join(problems))
    return "all named tests exist in the head and passed in the CI run"


def check_red_first(head, repo, branch, issue_number, spec_hash):
    if spec_hash is None:
        raise Refusal("no usable check-spec hash to compare the red-first result with")
    runs = list_head_runs(repo, branch, head, "red-first result")
    rf_runs = [item for item in runs if item.get("workflowName") == "Red first"]
    if not rf_runs:
        raise Refusal("missing red-first result: no Red first run for head %s" % head)
    for run_info in rf_runs:
        run_id = run_info.get("databaseId")
        if not run_id:
            raise Refusal("missing red-first result: the Red first run has no id")
        with tempfile.TemporaryDirectory() as folder:
            done = run(["gh", "run", "download", str(run_id), "--repo", repo, "--name",
                        "red-first-result-" + head, "--dir", folder], check=False)
            if done.returncode != 0:
                raise Refusal("missing red-first result artifact for head %s" % head)
            result_files = sorted(Path(folder).rglob("result.json"))
            if not result_files:
                raise Refusal("missing red-first result: no result.json was downloaded")
            if len(result_files) != 1:
                raise Refusal("the red-first artifact holds %d result.json files" % len(result_files))
            try:
                result = json.loads(result_files[0].read_text())
            except (OSError, json.JSONDecodeError):
                raise Refusal("the red-first result is not readable JSON")
        if not isinstance(result, dict):
            raise Refusal("the red-first result is not a JSON object")
        if not isinstance(result.get("head_sha"), str) or result.get("head_sha") != head:
            raise Refusal("the red-first result is for another head, not %s" % head)
        if result.get("ok") is not True:
            raise Refusal("the red-first result is not ok: %s" % one_line(result.get("reason") or "no reason given"))
        if not isinstance(result.get("spec_sha256"), str) or not result.get("spec_sha256"):
            raise Refusal("the red-first result lacks spec_sha256")
        if result.get("spec_sha256") != spec_hash:
            raise Refusal("the red-first result is for a different check-spec hash")
        issue_value = result.get("issue")
        if isinstance(issue_value, bool) or not isinstance(issue_value, (int, str)) \
                or (isinstance(issue_value, str) and not issue_value.isdigit()) or str(issue_value) == "":
            raise Refusal("the red-first result lacks issue")
        if str(issue_value) != str(issue_number):
            raise Refusal("the red-first result is for another issue")
    return "the red-first result for head %s is ok" % head


def check_nothing_weakened(base, head, changed):
    problems = []
    base_tests = []
    head_tests = []
    base_ignored = set()
    head_ignored = set()
    for path in changed:
        if not path.endswith(".rs"):
            continue
        for commit, target, ignored_set in ((base, base_tests, base_ignored), (head, head_tests, head_ignored)):
            for fn in parse_functions(git_file(commit, path)):
                full = "::".join(fn["mods"] + [fn["name"]])
                if fn["test"]:
                    target.append((path, full, fn))
                if fn["ignore"]:
                    ignored_set.add((path, full))
    for path, full, fn in base_tests:
        match = None
        for hpath, hfull, hfn in head_tests:
            if hpath == path and hfull == full:
                match = hfn
                break
        if match is None:
            problems.append("test function %s in %s was deleted or renamed" % (full, path))
        elif match["asserts"] < fn["asserts"]:
            problems.append("test %s in %s has fewer assert macro calls (%d, was %d)"
                            % (full, path, match["asserts"], fn["asserts"]))
    added_ignores = sorted(head_ignored - base_ignored)
    if added_ignores:
        path, full = added_ignores[0]
        problems.append("an #[ignore] was added to %s in %s" % (full, path))
    added_allow = [content for path, content in added_diff_lines(base, head)
                   if path == ".config/test-ignore-allowlist.txt"]
    if added_allow:
        problems.append("a line was added to .config/test-ignore-allowlist.txt: %s" % one_line(added_allow[0]))
    if problems:
        raise Refusal("; ".join(problems[:5]))
    return "no test was deleted, renamed or weakened and no ignore was added"


def check_docs(spec, changed):
    if spec is None:
        raise Refusal("no usable check-spec")
    if not spec["docs_required"]:
        return "docs are not required"
    if any(path.startswith("docs/") or path.endswith(".md") for path in changed):
        return "docs_required is true and a doc changed"
    raise Refusal("docs_required is true but no file under docs/ or *.md changed")


def added_diff_lines(base, head):
    done = subprocess.run(["git", "-c", "core.quotePath=false", "diff", "--unified=0", "--no-color",
                           "--no-renames", base, head], capture_output=True)
    if done.returncode != 0:
        raise Refusal("git diff failed while reading added lines")
    text = done.stdout.decode("utf-8", "surrogateescape")
    lines = []
    current = None
    in_hunk = False
    for line in text.split("\n"):
        if line.startswith("diff --git "):
            current = None
            in_hunk = False
            continue
        if not in_hunk and line.startswith("+++ "):
            target = line[4:]
            current = target[2:] if target.startswith("b/") else (None if target == "/dev/null" else target)
            continue
        if line.startswith("@@ "):
            in_hunk = True
            continue
        if in_hunk and line.startswith("+"):
            lines.append((current, line[1:]))
    return lines


def has_serial_comma(line):
    for match in re.finditer(r",[ \t]+and\b", line):
        prefix = re.split(r"[.;:!?]", line[:match.start()])[-1]
        parts = prefix.split(",")
        if len(parts) >= 2 and not any(part.strip().lower().startswith(("and ", "or ")) for part in parts[1:]):
            return True
    return False


def check_writing(base, head):
    dash_fail = None
    comma_fail = None
    for path, content in added_diff_lines(base, head):
        if dash_fail is None and ("\u2014" in content or "\u2013" in content):
            dash_fail = "%s has an em dash or en dash: %s" % (path or "<unknown>", one_line(content, 240))
        if comma_fail is None and path and path.endswith(".md") and has_serial_comma(content):
            comma_fail = "%s has a serial comma: %s" % (path, one_line(content, 240))
        if dash_fail and comma_fail:
            break
    if dash_fail:
        raise Refusal(dash_fail)
    if comma_fail:
        raise Refusal(comma_fail)
    return "no added line has an em dash, an en dash or a serial comma"


def main(argv):
    if len(argv) != 2 or not all(re.match(r"^[0-9]{1,9}$", a) for a in argv):
        print("usage: scripts/story-check.sh <issue> <pr>", file=sys.stderr)
        return 2
    issue_number, pr_number = argv
    repo = os.environ.get("REPO") or os.environ.get("GITHUB_REPOSITORY")
    if not repo:
        try:
            repo = run(["gh", "repo", "view", "--json", "nameWithOwner", "-q", ".nameWithOwner"]).stdout.strip()
        except Refusal as error:
            print("FAIL spec-trust: could not work out the repository: %s" % error_text(error))
            return 1
    if not re.match(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$", str(repo)):
        print("FAIL spec-trust: the repository must be owner/name")
        return 1

    pr = None
    issue = None
    try:
        pr = gh_json(["pr", "view", pr_number, "--repo", repo, "--json",
                      "number,headRefOid,baseRefOid,baseRefName,headRefName,createdAt"])
    except Exception:
        pr = None
    try:
        issue = gh_json(["issue", "view", issue_number, "--repo", repo, "--json", "number,labels,body"])
    except Exception:
        issue = None

    results = []
    spec = None
    spec_hash = None
    try:
        spec, _spec_text, spec_hash = check_spec_trust(pr, issue, repo, issue_number)
        results.append(("spec-trust", True, "the issue, spec hash comment and timing agree"))
    except Exception as error:
        results.append(("spec-trust", False, error_text(error)))

    head = None
    base = None
    branch = None
    changed = []
    base_error = None
    try:
        if pr is None:
            raise Refusal("no pull request metadata")
        head = pr.get("headRefOid")
        if not isinstance(head, str) or not SHA_RE.match(head):
            raise Refusal("the PR head is not a full commit sha")
        if git(["rev-parse", "--verify", "--quiet", head + "^{commit}"], check=False).returncode != 0:
            raise Refusal("the PR head %s is not in this checkout" % head)
        branch = pr.get("headRefName")
        if not isinstance(branch, str) or not REF_RE.match(branch):
            raise Refusal("the PR head branch is not a plain branch name")
        base_oid = pr.get("baseRefOid")
        base_candidates = []
        if isinstance(base_oid, str) and SHA_RE.match(base_oid):
            base_candidates.append(base_oid)
        base_name = pr.get("baseRefName")
        if isinstance(base_name, str) and REF_RE.match(base_name):
            base_candidates.extend(["origin/" + base_name, base_name])
        for candidate in base_candidates:
            if git(["rev-parse", "--verify", "--quiet", candidate + "^{commit}"], check=False).returncode == 0:
                base = candidate
                break
        if base is None:
            raise Refusal("the PR base commit is not in this checkout")
        merge_base = git(["merge-base", base, head], check=False)
        if merge_base.returncode != 0 or not merge_base.stdout.strip():
            raise Refusal("no merge base between the PR base and head")
        base = merge_base.stdout.strip()
        diff = git(["diff", "--name-only", "--no-renames", "-z", base, head], check=False)
        if diff.returncode != 0:
            raise Refusal("git diff against the base failed")
        changed = [p for p in diff.stdout.split("\0") if p]
    except Exception as error:
        base_error = error_text(error)

    for name, fn in (("scope", lambda: check_scope(spec, changed)),
                     ("tests", lambda: check_tests(spec, head, repo, branch)),
                     ("red-first", lambda: check_red_first(head, repo, branch, issue_number, spec_hash)),
                     ("nothing-weakened", lambda: check_nothing_weakened(base, head, changed)),
                     ("docs", lambda: check_docs(spec, changed)),
                     ("writing", lambda: check_writing(base, head))):
        if base_error is not None:
            results.append((name, False, base_error))
            continue
        if name != "red-first" and spec is None:
            results.append((name, False, "no usable check-spec"))
            continue
        try:
            results.append((name, True, fn()))
        except Exception as error:
            results.append((name, False, error_text(error)))

    for name, ok, reason in results:
        print("%s %s%s" % ("PASS" if ok else "FAIL", name, "" if ok else ": " + reason))
    return 0 if all(ok for _, ok, _ in results) else 1


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except Exception as error:
        print("FAIL spec-trust: %s" % error_text(error))
        sys.exit(1)
