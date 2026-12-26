"""Puts a commit on staging or into production, and an earlier version back.

The tags do the work: .github/workflows/deploy.yml starts when one of them arrives at GitHub.
"""

import argparse
import re
import subprocess
import sys

VERSION = re.compile(r"\d+\.\d+\.\d+")


def git(*arguments: str) -> str:
    """Run git and give back what it printed. A failure ends the script with git's own message."""
    done = subprocess.run(
        ["git", *arguments], capture_output=True, text=True, timeout=120, check=False
    )
    if done.returncode != 0:
        sys.exit(f"git {arguments[0]} failed: {done.stderr.strip()}")
    return done.stdout.strip()


def tag_of(version: str) -> str:
    if not VERSION.fullmatch(version):
        sys.exit(f"{version} isn't a version. It has three numbers, such as 1.4.2.")
    return f"v{version}"


def refuse_unfinished_work() -> None:
    if git("status", "--porcelain"):
        sys.exit("There are changes that aren't committed.")


def to_staging() -> None:
    """The tag `staging` stands on whatever is being tried out."""
    refuse_unfinished_work()
    git("tag", "--force", "staging")
    git("push", "--force", "origin", "refs/tags/staging")
    print(f"{git('log', '-1', '--format=%h %s')} is on its way to staging.")


def refuse_other_branches() -> None:
    """Production gets what is on main at GitHub and nothing else."""
    git("fetch", "--quiet", "origin", "main")
    if git("rev-parse", "HEAD") != git("rev-parse", "origin/main"):
        sys.exit("This isn't the newest commit of main. Run `git switch main && git pull` first.")


def released() -> list[str]:
    """Every version tag there is, the newest version first."""
    git("fetch", "--quiet", "--tags", "--force", "origin")
    return git("tag", "--list", "v*.*.*", "--sort=-version:refname").splitlines()


def notes_since(earlier: str | None) -> str:
    """The first line of each merged change since the version before."""
    commits = f"{earlier}..HEAD" if earlier else "HEAD"
    changes = git("log", "--first-parent", "--format=- %s", commits)
    return changes or "- Nothing but settings"


def confirm(question: str) -> None:
    if input(f"{question} [y/N] ").strip().lower() != "y":
        sys.exit("Nothing was done.")


def release(version: str) -> None:
    """Give the newest commit of main a version, which puts it into production."""
    tag = tag_of(version)
    refuse_unfinished_work()
    refuse_other_branches()
    tags = released()
    if tag in tags:
        sys.exit(f"{tag} is taken, also when its deployment failed. Use the next number.")
    notes = notes_since(tags[0] if tags else None)
    print(f"{tag} brings:\n{notes}\n")
    confirm(f"Put {tag} into production?")
    git("tag", "--annotate", tag, "--message", f"{tag}\n\n{notes}")
    git("push", "origin", f"refs/tags/{tag}")
    print(f"{tag} is on its way to production.")


def back(version: str) -> None:
    """Start the deployment of a version that was in production before."""
    tag = tag_of(version)
    if tag not in released():
        sys.exit(f"There is no {tag}.")
    confirm(f"Put {tag} back into production?")
    started = subprocess.run(
        ["gh", "workflow", "run", "deploy.yml", "--ref", "main", "--field", f"version={tag}"],
        timeout=60,
        check=False,
    )
    if started.returncode != 0:
        sys.exit("GitHub didn't start the deployment.")
    print(f"{tag} is on its way back to production.")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("staging", help="put the current commit on staging")
    for name, text in (
        ("release", "put the newest commit of main into production as a version"),
        ("back", "put an earlier version into production again"),
    ):
        command = commands.add_parser(name, help=text)
        command.add_argument("version", help="three numbers, such as 1.4.2")
    given = parser.parse_args()

    match given.command:
        case "staging":
            to_staging()
        case "release":
            release(given.version)
        case "back":
            back(given.version)


if __name__ == "__main__":
    main()
