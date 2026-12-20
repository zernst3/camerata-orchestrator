#!/usr/bin/env python3
"""Helpers of the red-first CI job (.github/workflows/red-first.yml, #1267).

A story labelled `check:script` carries a PO written spec in its issue body (epic #1265):

    ```toml check-spec
    paths = [...]  new_tests = [...]  must_still_pass = [...]
    red_first = "base" | "mutant"  mutant = [{ file, find, replace }]  docs_required = false
    ```

The job proves red first: with `base`, the PR's test files added to the merge base must fail
every new test and the head must pass them; with `mutant`, the head with the PO's mutant applied
must fail them and the clean head must pass them. Python 3.11+ standard library only (tomllib).

Subcommands, in the order the job runs them:

  resolve   find the PR's issue, keep it only when it has the check:script label, write the spec
  prepare   work out the test files, crates and nextest filterset from the diff, write plan.json
  overlay   copy the PR's test files into a checkout of the merge base ("base" mode)
  mutate    apply the PO's mutants to the working tree; each `find` must match exactly once
  verdict   read the two nextest JUnit files and write result.json; exit 1 unless it is green

Every value that reaches a shell or a nextest filterset is checked against a narrow character
set first, because the spec is text from an issue body.
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tomllib
import xml.etree.ElementTree as ET

LABEL = "check:script"
SPEC_RE = re.compile(r"^```toml check-spec[ \t]*\n(.*?)^```[ \t]*$", re.DOTALL | re.MULTILINE)
TEST_NAME_RE = re.compile(r"^[A-Za-z0-9_]+(::[A-Za-z0-9_]+)*$")
PACKAGE_RE = re.compile(r"^[A-Za-z0-9_-]+$")
REF_RE = re.compile(r"^[A-Za-z0-9._/-]+$")
SHA_RE = re.compile(r"^[0-9a-f]{40}$")
ROUND_BASE_PREFIXES = ("agent/", "claude/")
# The only refs whose copy of this script and of the workflow may grade a PR (#1395).
TRUSTED_GRADER_REFS = ("main", "feat/audit-report-export")
KEYS = {"paths", "new_tests", "must_still_pass", "red_first", "mutant", "docs_required"}


class SpecError(Exception):
    """The spec or the diff is not usable: the job goes red with this sentence."""


# ---- the spec ----------------------------------------------------------------------------


def extract_spec(body):
    """Return the text between the fences of the one `toml check-spec` block, CRLF as LF.

    The text is exactly what lies between the opening fence line and the closing fence line,
    the last line's newline included. Its SHA-256 is what the PO's `check-spec sha256:` comment
    holds (scripts/story-check.sh, #1266).
    """
    found = SPEC_RE.findall(body.replace("\r\n", "\n"))
    if len(found) != 1:
        raise SpecError("the issue body must hold exactly one `toml check-spec` block, it holds %d" % len(found))
    return found[0]


def parse_spec(text):
    try:
        spec = tomllib.loads(text)
    except tomllib.TOMLDecodeError as error:
        raise SpecError("the check-spec block is not valid TOML: %s" % error)
    unknown = sorted(set(spec) - KEYS)
    if unknown:
        raise SpecError("the check-spec block has unknown keys: %s" % ", ".join(unknown))
    for key in ("paths", "new_tests", "must_still_pass", "mutant"):
        spec.setdefault(key, [])
        if not isinstance(spec[key], list):
            raise SpecError("`%s` must be a list" % key)
    spec.setdefault("docs_required", False)
    if spec.get("red_first") not in ("base", "mutant"):
        raise SpecError('`red_first` must be "base" or "mutant"')
    if not spec["new_tests"]:
        raise SpecError("`new_tests` is empty: there is nothing to prove red first")
    for name in spec["new_tests"]:
        if not isinstance(name, str) or not TEST_NAME_RE.match(name):
            raise SpecError("`new_tests` entry %r is not a test path of letters, digits, _ and ::" % (name,))
    if spec["red_first"] == "mutant":
        if not spec["mutant"]:
            raise SpecError('red_first = "mutant" needs at least one `mutant` entry')
        for item in spec["mutant"]:
            if not isinstance(item, dict) or set(item) != {"file", "find", "replace"}:
                raise SpecError("each `mutant` entry is exactly { file, find, replace }")
            if not all(isinstance(item[k], str) for k in item) or not item["find"]:
                raise SpecError("each `mutant` entry needs strings, and a non-empty `find`")
            check_repo_path(item["file"])
    return spec


def check_repo_path(path):
    parts = path.split("/")
    if path.startswith("/") or ".." in parts or "" in parts or "\\" in path:
        raise SpecError("%r is not a plain path inside the repository" % path)
    if parts[0] in (".git", ".github"):
        raise SpecError("%r is under %s, which a mutant may not touch" % (path, parts[0]))


# ---- resolve -----------------------------------------------------------------------------


def run(cmd, cwd=None):
    done = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)
    if done.returncode != 0:
        raise SpecError("%s failed: %s" % (" ".join(cmd[:3]), done.stderr.strip()[:300]))
    return done.stdout


def gh_json(args):
    return json.loads(run(["gh"] + args))


LINK_RE = re.compile(r"\b(?:closes|closed|fixes|fixed|resolves|resolved|refs?|issue|story)\b:?\s+#(\d+)", re.IGNORECASE)


def check_dispatch(pr, args):
    """Refuse a dispatched run whose inputs do not describe the PR as it is now (#1395).

    A dispatch carries the head sha the publish job pushed and runs on the PR's base branch.
    The PR must still be open, still be on that head and still be based on that branch; if not,
    the run goes red with the reason, and no spec is written.
    """
    if args.expect_head:
        head = pr.get("headRefOid", "")
        if head != args.expect_head:
            raise SpecError("the PR head %s differs from the dispatched head %s: the PR moved on, dispatch again"
                            % (head[:12], args.expect_head[:12]))
    if args.expect_base:
        base = pr.get("baseRefName", "")
        # The grading code is the dispatch ref's (a trusted integration branch). The PR's own base
        # may also be a round build's previous agent branch: it is only the tree the diff is
        # taken against, never grading code.
        if base != args.expect_base and not base.startswith(ROUND_BASE_PREFIXES):
            raise SpecError("PR %s is based on %s, which is neither %s, the branch this run is from, nor an agent/ or claude/ branch"
                            % (pr.get("number"), base, args.expect_base))
    if pr.get("state", "OPEN") != "OPEN":
        raise SpecError("PR %s is not open (%s)" % (pr.get("number"), pr.get("state")))


def cmd_resolve(args):
    pr = gh_json(["pr", "view", str(args.pr), "--repo", args.repo, "--json",
                  "number,state,headRefOid,baseRefName,body,closingIssuesReferences"])
    check_dispatch(pr, args)
    candidates = [ref["number"] for ref in pr.get("closingIssuesReferences") or []]
    for number in LINK_RE.findall(pr.get("body") or ""):
        if int(number) not in candidates:
            candidates.append(int(number))
    labelled = []
    for number in candidates:
        issue = gh_json(["issue", "view", str(number), "--repo", args.repo, "--json", "number,labels,body"])
        if LABEL in [label["name"] for label in issue.get("labels", [])]:
            labelled.append(issue)
    out = {"applies": "false", "summary": "not a check:script story"}
    if len(labelled) > 1:
        raise SpecError("the PR links %d issues labelled %s; it must link one" % (len(labelled), LABEL))
    os.makedirs(args.out, exist_ok=True)
    if labelled:
        issue = labelled[0]
        text = extract_spec(issue["body"] or "")
        spec = parse_spec(text)
        head, base = pr["headRefOid"], pr["baseRefName"]
        if not SHA_RE.match(head) or not REF_RE.match(base):
            raise SpecError("the PR head or base is not a plain sha or branch name")
        with open(os.path.join(args.out, "spec.json"), "w") as handle:
            json.dump({"issue": issue["number"], "spec": spec, "spec_sha256":
                       hashlib.sha256(text.encode()).hexdigest(), "head": head, "base_ref": base}, handle)
        out = {"applies": "true", "head": head, "base_ref": base, "issue": str(issue["number"])}
    emit_outputs(out)
    print("resolve:", json.dumps(out))
    if out.get("summary") and os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as handle:
            handle.write("Red first: %s\n" % out["summary"])
    return 0


def emit_outputs(values):
    path = os.environ.get("GITHUB_OUTPUT")
    if not path:
        return
    with open(path, "a") as handle:
        for key, value in values.items():
            handle.write("%s=%s\n" % (key, value))


# ---- prepare -----------------------------------------------------------------------------


def git(args, cwd):
    return run(["git"] + args, cwd=cwd)


def is_test_file(path):
    """A test file: anything under a `tests` folder (fixtures and snapshots too), or a .rs file named tests.rs, *_tests.rs or *_test.rs.

    Tests written inline in a source file (a `#[cfg(test)]` module) cannot be separated from the
    code they test, so a "base" spec must use a test file; "mutant" has no such limit.
    """
    parts = path.split("/")
    base = parts[-1]
    # Any file under a `tests` folder counts, not only .rs: a new fixture or snapshot the test reads
    # must be on the base tree too, or the base run fails on the missing file and not on the behavior.
    if "tests" in parts[:-1]:
        return True
    if not base.endswith(".rs"):
        return False
    return base == "tests.rs" or base.endswith("_tests.rs") or base.endswith("_test.rs")


def package_of(path, repo):
    """The name of the Cargo package that owns a file: the nearest Cargo.toml with [package]."""
    folder = os.path.dirname(path)
    while True:
        manifest = os.path.join(repo, folder, "Cargo.toml")
        if os.path.isfile(manifest):
            with open(manifest, "rb") as handle:
                package = tomllib.load(handle).get("package")
            if package and "name" in package:
                name = package["name"]
                if isinstance(name, str) and PACKAGE_RE.match(name):
                    return name
                raise SpecError("%s has a package name this job will not pass to cargo" % manifest)
        if not folder:
            raise SpecError("no Cargo package owns %s" % path)
        folder = os.path.dirname(folder)


def filterset_of(names):
    """A nextest filterset naming every test exactly.

    `binary::test` is an integration test (binary + test name); a longer module path is a lib
    test, whose full name is the test name. Both readings are offered, so neither is guessed.
    """
    parts = []
    for name in names:
        if "::" in name:
            binary, rest = name.split("::", 1)
            parts.append("(binary(%s) & test(=%s))" % (binary, rest))
        parts.append("test(=%s)" % name)
    return " | ".join(parts)


def cmd_prepare(args):
    with open(args.spec) as handle:
        data = json.load(handle)
    spec = data["spec"]
    if not (SHA_RE.match(args.head) and REF_RE.match(args.base_ref)):
        raise SpecError("bad head or base")
    merge_base = git(["merge-base", "origin/" + args.base_ref, args.head], args.repo_dir).strip()
    changes = git(["diff", "--name-status", "--no-renames", merge_base, args.head], args.repo_dir)
    present = []
    for line in changes.splitlines():
        status, path = line.split("\t", 1)
        if status != "D":
            present.append(path)
    test_files = [path for path in present if is_test_file(path)]
    mutant_files = sorted({item["file"] for item in spec["mutant"]}) if spec["red_first"] == "mutant" else []
    if spec["red_first"] == "base" and not test_files:
        raise SpecError('red_first = "base" needs the PR to add a test file (under tests/ or named *_tests.rs); it changed none')
    packages = sorted({package_of(path, args.repo_dir) for path in test_files + mutant_files})
    if not packages:
        raise SpecError("no Cargo package to test: the PR changed no test file and the spec has no mutant")
    plan = {
        "mode": spec["red_first"], "issue": data["issue"], "spec_sha256": data["spec_sha256"],
        "head": args.head, "merge_base": merge_base, "new_tests": spec["new_tests"],
        "test_files": test_files, "mutant": spec["mutant"], "packages": packages,
        "filterset": filterset_of(spec["new_tests"]),
        "pkg_args": " ".join("-p " + name for name in packages),
    }
    os.makedirs(args.out, exist_ok=True)
    with open(os.path.join(args.out, "plan.json"), "w") as handle:
        json.dump(plan, handle, indent=1)
    emit_outputs({"mode": plan["mode"], "merge_base": merge_base, "pkg_args": plan["pkg_args"],
                  "filterset": plan["filterset"]})
    print("prepare: mode %s, packages %s, test files %s" % (plan["mode"], packages, test_files))
    return 0


# ---- overlay and mutate ------------------------------------------------------------------


def cmd_overlay(args):
    with open(args.plan) as handle:
        plan = json.load(handle)
    for path in plan["test_files"]:
        check_repo_path(path)
        target = os.path.join(args.dst, path)
        os.makedirs(os.path.dirname(target), exist_ok=True)
        shutil.copyfile(os.path.join(args.src, path), target)
        print("overlay:", path)
    return 0


def cmd_mutate(args):
    with open(args.plan) as handle:
        plan = json.load(handle)
    contents = {}
    for item in plan["mutant"]:
        check_repo_path(item["file"])
        path = os.path.join(args.repo_dir, item["file"])
        if item["file"] not in contents:
            if not os.path.isfile(path):
                raise SpecError("mutant file %s does not exist" % item["file"])
            with open(path, newline="") as handle:
                contents[item["file"]] = handle.read()
        count = contents[item["file"]].count(item["find"])
        if count != 1:
            raise SpecError("mutant `find` matches %d times in %s, it must match exactly once: %r"
                            % (count, item["file"], item["find"][:80]))
        contents[item["file"]] = contents[item["file"]].replace(item["find"], item["replace"], 1)
    for name, text in contents.items():
        with open(os.path.join(args.repo_dir, name), "w", newline="") as handle:
            handle.write(text)
        print("mutate: applied to", name)
    return 0


# ---- verdict -----------------------------------------------------------------------------


def matches(spec_name, classname, name):
    if name == spec_name:
        return True
    if "::" in spec_name:
        binary, rest = spec_name.split("::", 1)
        return name == rest and classname.split("::")[-1] == binary
    return False


def read_run(xml_path, exit_path, log_path):
    """Return (junit tests or None, exit code or None, build failed)."""
    code = None
    if os.path.isfile(exit_path):
        with open(exit_path) as handle:
            text = handle.read().strip()
        code = int(text) if text.isdigit() else None
    log = ""
    if os.path.isfile(log_path):
        with open(log_path, errors="replace") as handle:
            log = handle.read()
    build_failed = bool(code) and ("could not compile" in log or re.search(r"^error(\[E\d+\])?:", log, re.MULTILINE) is not None)
    if not os.path.isfile(xml_path):
        return None, code, build_failed
    tests = []
    for case in ET.parse(xml_path).getroot().iter("testcase"):
        failed = case.find("failure") is not None or case.find("error") is not None
        skipped = case.find("skipped") is not None
        tests.append((case.get("classname", ""), case.get("name", ""), "skipped" if skipped else "fail" if failed else "pass"))
    return tests, code, build_failed


def status_of(spec_name, run_data):
    tests, _code, build_failed = run_data
    if tests is None:
        return "build_failed" if build_failed else "missing"
    for classname, name, status in tests:
        if matches(spec_name, classname, name):
            return status
    return "missing"


def cmd_verdict(args):
    # grader_ref and grader_sha: where the grading code (this script and the workflow) came from.
    # This verdict refuses to be green when grader_ref is not a trusted integration branch, and says
    # so in `reason` and in `grader_trusted`. The EM's reading of the result is outside this script.
    result = {"schema": 1, "head_sha": args.head, "grader_ref": args.grader_ref, "grader_sha": args.grader_sha,
              "grader_trusted": args.grader_ref in TRUSTED_GRADER_REFS, "ok": False, "reason": "", "tests": []}
    if not os.path.isfile(args.plan):
        result["reason"] = "the job stopped before it had a plan: read the job log"
    else:
        with open(args.plan) as handle:
            plan = json.load(handle)
        result.update(mode=plan["mode"], issue=plan["issue"], spec_sha256=plan["spec_sha256"])
        first = read_run(args.first + ".xml", args.first + ".exit", args.first + ".log")
        head = read_run(args.head_run + ".xml", args.head_run + ".exit", args.head_run + ".log")
        first_label = "the base with the PR's test files" if plan["mode"] == "base" else "the head with the mutant"
        problems = []
        for name in plan["new_tests"]:
            before, after = status_of(name, first), status_of(name, head)
            result["tests"].append({"name": name, "first_run": before, "head": after})
            if before in ("pass", "skipped"):
                problems.append("%s passes on %s, it must fail" % (name, first_label))
            elif before == "build_failed" and plan["mode"] == "mutant":
                problems.append("%s: the mutant does not compile; it must build and break the behavior" % name)
            elif before == "missing":
                problems.append("%s was not found in the run on %s" % (name, first_label))
            if after != "pass":
                problems.append("%s is %s on the clean head, it must pass" % (name, after))
        if not os.path.isfile(args.first + ".exit") or not os.path.isfile(args.head_run + ".exit"):
            problems.append("a run did not finish (a step before it failed): read the job log")
        result["reason"] = "; ".join(problems)
        result["ok"] = not problems
    if not result["grader_trusted"]:
        refusal = "the grading code came from %r, which is not a trusted grader ref (%s): the result is refused" % (
            args.grader_ref, " or ".join(TRUSTED_GRADER_REFS))
        result["ok"] = False
        result["reason"] = "; ".join(part for part in (result["reason"], refusal) if part)
    out_dir = os.path.dirname(args.out)
    if out_dir:
        os.makedirs(out_dir, exist_ok=True)
    with open(args.out, "w") as handle:
        json.dump(result, handle, indent=1)
    for entry in result["tests"]:
        print("  %-9s first run: %-12s head: %s" % ("TEST", entry["first_run"], entry["head"]), entry["name"])
    print("red-first:", "GREEN" if result["ok"] else "RED: " + result["reason"])
    return 0 if result["ok"] else 1


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = parser.add_subparsers(dest="command", required=True)
    p = sub.add_parser("resolve")
    p.add_argument("--repo", required=True)
    p.add_argument("--pr", type=int, required=True)
    p.add_argument("--out", required=True)
    p.add_argument("--expect-head", default="", help="a dispatch: the head sha it was started for")
    p.add_argument("--expect-base", default="", help="a dispatch: the branch the run is from, the PR's base")
    p.set_defaults(fn=cmd_resolve)
    p = sub.add_parser("prepare")
    p.add_argument("--spec", required=True)
    p.add_argument("--head", required=True)
    p.add_argument("--base-ref", required=True)
    p.add_argument("--repo-dir", default=".")
    p.add_argument("--out", required=True)
    p.set_defaults(fn=cmd_prepare)
    p = sub.add_parser("overlay")
    p.add_argument("--plan", required=True)
    p.add_argument("--src", default=".")
    p.add_argument("--dst", required=True)
    p.set_defaults(fn=cmd_overlay)
    p = sub.add_parser("mutate")
    p.add_argument("--plan", required=True)
    p.add_argument("--repo-dir", default=".")
    p.set_defaults(fn=cmd_mutate)
    p = sub.add_parser("verdict")
    p.add_argument("--plan", required=True)
    p.add_argument("--first", required=True, help="path prefix of the first run: <prefix>.xml, .exit, .log")
    p.add_argument("--head-run", required=True, help="path prefix of the head run")
    p.add_argument("--head", required=True, help="the head sha the result is keyed by")
    p.add_argument("--grader-ref", default="", help="the ref the grading code came from")
    p.add_argument("--grader-sha", default="", help="the commit of the grading code")
    p.add_argument("--out", required=True)
    p.set_defaults(fn=cmd_verdict)
    args = parser.parse_args(argv)
    try:
        return args.fn(args)
    except SpecError as error:
        print("red-first: RED: %s" % error, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
