// Makes the branches of a version and sends the app to the testers and to the stores.
// docs/releasing.md says when to use which command.
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

const APP_SETTINGS = "app.json";

function stop(message) {
  console.error(message);
  process.exit(1);
}

/** Runs a program and gives back what it printed. */
function read(program, ...given) {
  return execFileSync(program, given, { encoding: "utf8", timeout: 60_000 }).trim();
}

/** Runs a program whose output the person at the keyboard should see. */
function run(program, ...given) {
  execFileSync(program, given, { stdio: "inherit" });
}

function versionFrom(text) {
  const numbers = /^(\d+)\.(\d+)\.(\d+)$/.exec(text ?? "");
  if (!numbers) {
    stop("Give a version with three numbers, such as 5.9.1.");
  }
  const [, major, minor, patch] = numbers;
  return { full: text, line: `${major}.${minor}`, patch: Number(patch) };
}

/** A version that ends in 0 has a release branch, every other one is a hotfix of its own. */
function branchOf(version) {
  return version.patch === 0 ? `release/${version.line}` : `hotfix/${version.full}`;
}

function refuseUnfinishedWork() {
  if (read("git", "status", "--porcelain")) {
    stop("There are changes that aren't committed.");
  }
}

function currentBranch() {
  return read("git", "branch", "--show-current");
}

/** The number that customers see in the store. It belongs to the branch of the version. */
function writeVersion(version) {
  const settings = JSON.parse(readFileSync(APP_SETTINGS, "utf8"));
  if (settings.expo.version === version.full) {
    return;
  }
  settings.expo.version = version.full;
  writeFileSync(APP_SETTINGS, `${JSON.stringify(settings, null, 2)}\n`);
  run("git", "commit", "--message", `Version ${version.full}`, APP_SETTINGS);
}

function sendToTesters() {
  run("npm", "run", "check");
  run("npx", "eas-cli@28.5.0", "build", "--platform", "all", "--profile", "testers", "--non-interactive");
}

/** Starts the branch of a new version from main. */
function cut(version) {
  if (version.patch !== 0) {
    stop("A new version ends in 0. For a repair use `hotfix`.");
  }
  refuseUnfinishedWork();
  run("git", "fetch", "origin", "main");
  run("git", "switch", "--create", branchOf(version), "origin/main");
  writeVersion(version);
  run("git", "push", "--set-upstream", "origin", branchOf(version));
  sendToTesters();
}

/** Copies a repair that is on main to the version that the testers have. */
function pick(commit) {
  if (!/^[0-9a-f]{7,40}$/.test(commit ?? "")) {
    stop("Give the commit on main, such as 3fa9c1e.");
  }
  if (!currentBranch().startsWith("release/")) {
    stop("Switch to the release branch first.");
  }
  refuseUnfinishedWork();
  run("git", "fetch", "origin", "main");
  const onMain = read("git", "branch", "--remotes", "--contains", commit, "--list", "origin/main");
  if (!onMain) {
    stop(`${commit} isn't on main yet. Merge it there first.`);
  }
  run("git", "cherry-pick", "-x", commit);
  run("git", "push");
  sendToTesters();
}

/** Starts the branch for a repair from the version that is in the stores. */
function hotfix(version) {
  if (version.patch === 0) {
    stop("A repair doesn't end in 0, such as 5.9.1.");
  }
  refuseUnfinishedWork();
  run("git", "fetch", "origin", "--tags");
  const inStores = `v${version.line}.${version.patch - 1}`;
  run("git", "switch", "--create", branchOf(version), inStores);
  writeVersion(version);
  run("git", "push", "--set-upstream", "origin", branchOf(version));
  console.log(`Commit the repair on ${branchOf(version)}, then \`npm run release ship ${version.full}\`.`);
}

/** Sends the branch of a version to both stores. */
function ship(version) {
  const branch = branchOf(version);
  const tag = `v${version.full}`;
  if (currentBranch() !== branch) {
    stop(`Switch to ${branch} first.`);
  }
  refuseUnfinishedWork();
  if (read("git", "tag", "--list", tag)) {
    stop(`${version.full} is in the stores already.`);
  }
  run("npm", "run", "check");
  run("npx", "eas-cli@28.5.0", "build", "--platform", "all", "--profile", "stores", "--auto-submit", "--non-interactive");
  run("git", "tag", "--annotate", tag, "--message", `Version ${version.full}`);
  run("git", "push", "origin", branch, tag);

  if (branch.startsWith("hotfix/")) {
    const title = `Bring the repair of ${version.full} to main`;
    const body = `Merge this today. Keep the version number that main has in ${APP_SETTINGS}.`;
    run("gh", "pr", "create", "--base", "main", "--head", branch, "--title", title, "--body", body);
  }
  console.log(`${version.full} is on its way to the stores.`);
}

const { positionals } = parseArgs({ allowPositionals: true });
const [command, given] = positionals;

switch (command) {
  case "cut":
    cut(versionFrom(given));
    break;
  case "pick":
    pick(given);
    break;
  case "hotfix":
    hotfix(versionFrom(given));
    break;
  case "ship":
    ship(versionFrom(given));
    break;
  default:
    stop("Use cut, pick, hotfix or ship.");
}
