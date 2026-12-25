/**
 * Larkfield Maps is an open source map viewer, and people report problems as issues on GitHub.
 * The mender takes the open ones, lets Claude work on each in a checkout of its own and opens a
 * pull request that one of us reads. Cron starts it every hour on the build machine, as the user
 * who also signs and publishes the releases.
 */
import { execFile } from "node:child_process";
import { mkdir, rm } from "node:fs/promises";
import path from "node:path";
import { promisify } from "node:util";

import Anthropic from "@anthropic-ai/sdk";
import { query } from "@anthropic-ai/claude-agent-sdk";
import { Octokit } from "@octokit/rest";
import { z } from "zod";

const run = promisify(execFile);

const settings = z
  .object({
    ANTHROPIC_API_KEY: z.string().min(1),
    GITHUB_TOKEN: z.string().min(1),
    MAIN_CHECKOUT: z.string().default("/home/build/larkfield-maps"),
    WORK_FOLDER: z.string().default("/home/build/mender"),
    ISSUES_AT_ONCE: z.coerce.number().int().min(1).max(10).default(3),
  })
  .parse(process.env);

const project = { owner: "larkfield", repo: "larkfield-maps" };
const github = new Octokit({ auth: settings.GITHUB_TOKEN, request: { timeout: 20_000 } });
const claude = new Anthropic({ apiKey: settings.ANTHROPIC_API_KEY, timeout: 60_000 });

/** How GitHub names the people who belong to the project. */
const TEAM = ["OWNER", "MEMBER", "COLLABORATOR"];

type Issue = { number: number; title: string; body: string };

async function git(folder: string, ...args: string[]): Promise<string> {
  const { stdout } = await run("git", args, { cwd: folder, timeout: 120_000 });
  return stdout.trim();
}

function branchOf(issue: Issue): string {
  return `mender/issue-${issue.number}`;
}

async function branchesOnGitHub(): Promise<Set<string>> {
  const refs = await github.paginate(github.rest.git.listMatchingRefs, {
    ...project,
    ref: "heads/mender/",
    per_page: 100,
  });
  return new Set(refs.map((found) => found.ref.replace("refs/heads/", "")));
}

/** The oldest open issues that the mender hasn't worked on yet. */
async function nextIssues(): Promise<Issue[]> {
  const started = await branchesOnGitHub();
  const open = await github.paginate(github.rest.issues.listForRepo, {
    ...project,
    state: "open",
    sort: "created",
    direction: "asc",
    per_page: 100,
  });
  return open
    .filter((issue) => !issue.pull_request)
    .filter((issue) => TEAM.includes(issue.author_association ?? "NONE"))
    .map(({ number, title, body }) => ({ number, title, body: body ?? "" }))
    .filter((issue) => !started.has(branchOf(issue)))
    .slice(0, settings.ISSUES_AT_ONCE);
}

/** Wishes and half sentences wait for one of us; the mender takes what says how it goes wrong. */
async function saysWhatGoesWrong(issue: Issue): Promise<boolean> {
  const answer = await claude.messages.create({
    model: "claude-haiku-5-5",
    max_tokens: 1000,
    system:
      "You sort the issues of a map viewer. Answer yes when the issue says what goes wrong and " +
      "how to see it, otherwise no. Answer with that one word.",
    messages: [{ role: "user", content: `${issue.title}\n\n${issue.body}`.slice(0, 20_000) }],
  });
  const text = answer.content.flatMap((part) => (part.type === "text" ? [part.text] : [])).join("");
  return /^yes\b/i.test(text.trim());
}

async function freshCheckout(name: string, branch: string): Promise<string> {
  const folder = path.join(settings.WORK_FOLDER, name);
  await mkdir(settings.WORK_FOLDER, { recursive: true });
  await rm(folder, { recursive: true, force: true });
  await git(settings.MAIN_CHECKOUT, "worktree", "prune");
  await git(settings.MAIN_CHECKOUT, "fetch", "origin", "main");
  await git(settings.MAIN_CHECKOUT, "worktree", "add", "-B", branch, folder, "origin/main");
  await run("npm", ["ci"], { cwd: folder, timeout: 600_000 });
  return folder;
}

async function removeCheckout(folder: string) {
  await git(settings.MAIN_CHECKOUT, "worktree", "remove", "--force", folder);
}

/** Lets Claude change the files of one checkout and returns what it says about its work. */
async function workOn(issue: Issue, folder: string): Promise<string | undefined> {
  const session = query({
    prompt:
      `Work on issue ${issue.number} of this project: ${issue.title}\n\n${issue.body}\n\n` +
      "Find the cause, change as little as possible, add a test and run npm test. " +
      "End with a summary of the change in at most ten lines.",
    options: {
      cwd: folder,
      model: "claude-opus-5-6",
      maxTurns: 60,
      maxBudgetUsd: 4,
      settingSources: [],
      allowedTools: ["Read", "Glob", "Grep", "Edit", "Write", "Bash(npm test)"],
      permissionMode: "dontAsk",
    },
  });
  for await (const message of session) {
    if (message.type === "result") {
      return message.subtype === "success" ? message.result : undefined;
    }
  }
  return undefined;
}

async function mend(issue: Issue) {
  if (!(await saysWhatGoesWrong(issue))) {
    console.log(`issue ${issue.number}: left for the team`);
    return;
  }
  const branch = branchOf(issue);
  const folder = await freshCheckout(`issue-${issue.number}`, branch);
  try {
    const summary = await workOn(issue, folder);
    const changed = await git(folder, "status", "--porcelain");
    if (!summary || !changed) {
      console.log(`issue ${issue.number}: nothing to propose`);
      return;
    }
    await git(folder, "add", "--all");
    await git(folder, "commit", "--message", `Work on issue ${issue.number}`);
    await git(folder, "push", "--force", "origin", branch);
    await github.rest.pulls.create({
      ...project,
      base: "main",
      head: branch,
      title: `Mender: ${issue.title}`.slice(0, 200),
      body: `For issue ${issue.number}.\n\n${summary}`,
      draft: true,
    });
    console.log(`issue ${issue.number}: pull request opened`);
  } finally {
    await removeCheckout(folder);
  }
}

/** On Mondays: a few lines on what changed in the week, as a draft for the release notes. */
async function writeWeek() {
  const folder = await freshCheckout("week", "mender/week");
  try {
    const changes = await git(folder, "log", "--since=7.days", "--no-merges", "--stat", "origin/main");
    const session = query({
      prompt:
        "Here are the commits of the last week. Write release notes of at most 15 lines for " +
        `people who use the map viewer. Read the changed files where you need to.\n\n${changes}`,
      options: {
        cwd: folder,
        model: "claude-sonnet-5-6",
        maxTurns: 20,
        maxBudgetUsd: 1,
        settingSources: [],
        allowedTools: ["Read", "Glob", "Grep"],
        permissionMode: "dontAsk",
      },
    });
    for await (const message of session) {
      if (message.type === "result" && message.subtype === "success") {
        const day = new Date().toISOString().slice(0, 10);
        await github.rest.issues.create({
          ...project,
          title: `Release notes, week to ${day}`,
          body: message.result,
          labels: ["release-notes"],
        });
      }
    }
  } finally {
    await removeCheckout(folder);
  }
}

async function main() {
  const task = process.argv[2];
  if (task === "week") {
    await writeWeek();
    return;
  }
  if (task !== "mend") {
    throw new Error("say what to do: mend or week");
  }
  for (const issue of await nextIssues()) {
    try {
      await mend(issue);
    } catch (error) {
      console.error(`issue ${issue.number}:`, error instanceof Error ? error.message : error);
    }
  }
}

main().catch((error: unknown) => {
  console.error("the mender stopped:", error instanceof Error ? error.message : error);
  process.exitCode = 1;
});
