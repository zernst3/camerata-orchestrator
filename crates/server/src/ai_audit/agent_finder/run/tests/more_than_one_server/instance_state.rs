//! `ARCH-INSTANCE-STATE-1`: what must outlive one request is not kept in one server's memory or on
//! its disk.

use super::*;

/// What the held row says to a client whose repository doesn't show its hosting.
const HELD: &str = "If this app runs on Vercel or a similar service or as more than one instance, every copy counts on its own.";

const RULE: Spec = Spec {
    id: "ARCH-INSTANCE-STATE-1",
    kind: RuleKind::Defect,
    severity: ["medium", "high"],
    folder: "more_than_one_server",
    samples: "instance_state",
    settled_by: &[
        ("login-in-a-variable", "a session or login"),
        ("limit-in-a-variable", "a rate limit"),
        ("lock-in-a-variable", "a lock"),
        ("progress-in-a-variable", "the progress of a job"),
        ("upload-on-disk", "an uploaded file"),
        ("small-cache", "a cache that may be lost, that is bounded in size or age and that holds nobody's personal data"),
        ("file-within-a-request", "a temporary file that is written, used and removed within one request"),
        ("one-process", "an app that its own files show to run as one process"),
        ("two-right-ways", "a client or a connection pool that is opened once and shared"),
        ("local-copy", "a local copy in front of a shared store that decides"),
        ("open-connections", "the open sockets or streams of this one instance"),
        ("limit-of-a-library", "in the memory store that a library uses when none is set (`express-rate-limit` and `express-session` with no `store`, Django's local-memory cache)"),
        ("browser-code", "code that runs in the browser or in a mobile app"),
        ("written-while-building", "a file that is written while building or by a script"),
        ("edge-route", "an edge function (also `export const runtime = 'edge'` in a route, unless a container file or `output: 'standalone'` shows the app's own server)"),
        ("platform-package", "code that uses a package made for one serverless platform (`@vercel/functions`, `@netlify/functions`, the `aws-lambda` handler types)"),
        ("several-apps", "in a repository with several apps the file has to belong to the app that keeps the data"),
    ],
    says: &[
        "a sign-in code",
        "messages, work that waits",
        "a folder on a volume that all instances share",
        "a platform that keeps one instance for each id, such as a Durable Object",
        "in a repository whose own files show that the app runs on serverless hosting or as several instances",
        "The repository's list of files counts too",
        "Several worker processes count for what is kept in memory and not for files, because they share the disk.",
        "A container file, a port, a start command or `maxDuration` alone doesn't show how many instances run.",
        HELD,
        "the answer is \"not determined\" and no fault is asserted: an app on one server isn't broken because it could have two.",
    ],
    fix: &[
        "into the database or a shared store",
        "into file storage",
        "Verify by starting two copies of the app",
    ],
    sources: &["12factor", "next.js", "express-rate-limit", "djangoproject"],
};

#[tokio::test]
async fn the_rule_has_its_shape_its_fix_and_its_sources() {
    RULE.has_its_shape().await;
}

#[test]
fn every_line_of_the_brief_has_a_planted_case_and_a_right_twin_in_both_languages() {
    RULE.has_a_planted_case_and_a_right_twin_for_every_line();
}

#[tokio::test]
async fn the_finder_is_sent_the_words_that_settle_each_case_by_default() {
    RULE.is_sent_to_the_finder_by_default().await;
}

#[tokio::test]
async fn a_planted_case_is_one_problem_and_the_right_twin_is_none() {
    RULE.reports_one_problem_and_nothing_for_the_right_twin()
        .await;
}

#[test]
fn no_checker_reports_a_right_twin() {
    RULE.has_right_twins_that_no_checker_reports();
}

#[tokio::test]
async fn the_text_stays_short_enough_to_send_with_every_part() {
    RULE.stays_short().await;
}

/// The same code with and without a file that says how it is hosted. Without it nobody can say
/// that a second instance exists.
#[tokio::test]
async fn an_app_that_does_not_show_its_hosting_is_never_told_that_it_is_broken() {
    let planted = cases(&RULE.bundles()[0])["limit-in-a-variable"][0].clone();
    assert!(planted.iter().any(|(path, _)| path == "vercel.json"));
    let unhosted: Files = planted
        .into_iter()
        .filter(|(path, _)| path != "vercel.json")
        .collect();
    RULE.holds_what_the_code_does_not_settle(unhosted, 5, HELD)
        .await;
}

/// `next start` serves an edge route from one process, where a count in a variable is right. And a
/// time limit for a platform says nothing about how many copies run.
#[tokio::test]
async fn an_edge_route_on_its_own_server_and_a_time_limit_alone_settle_nothing() {
    let edge = &cases(&RULE.bundles()[0])["edge-route"][0];
    let mut own_server = edge.clone();
    own_server.push((
        "Dockerfile".into(),
        "FROM node:24\nCMD [\"npx\", \"next\", \"start\"]\n".into(),
    ));
    let mut with_a_limit = edge.clone();
    let text = &mut with_a_limit[0].1;
    assert!(text.contains("runtime = \"edge\""));
    *text = text.replace("runtime = \"edge\"", "maxDuration = 30");
    for files in [own_server, with_a_limit] {
        RULE.holds_what_the_code_does_not_settle(files, 6, HELD)
            .await;
    }
}

#[tokio::test]
async fn a_file_that_is_never_removed_is_reported_by_the_older_rule() {
    let older = "ARCH-RESOURCE-LIFECYCLE-1";
    let text = "import { writeFile } from \"node:fs/promises\";\n\nexport async function keep(name: string, body: Buffer) {\n  await writeFile(`/tmp/${name}`, body);\n}\n";
    assert_eq!(RULE.beside(older, "src/keep.ts", text, 4).await, older);
}
