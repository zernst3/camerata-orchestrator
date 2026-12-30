//! The steps of a workflow of GitHub, and where the files of the repository lie while they run.

use super::times;

/// The times under `schedule:`, with their lines.
pub(super) fn clock(text: &str) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    let mut around: Option<usize> = None;
    for (line, i) in text.lines().zip(1..) {
        let inner = line.trim_start();
        if inner.is_empty() || inner.starts_with('#') {
            continue;
        }
        let depth = line.len() - inner.len();
        if let Some(outer) = around {
            // The list may stand as deep as its key.
            if depth > outer || (depth == outer && inner.starts_with('-')) {
                let item = inner.trim_start_matches('-').trim_start();
                found.extend(item.strip_prefix("cron:").map(|time| (i, value(time))));
                continue;
            }
        }
        if inner.starts_with("jobs:") {
            break;
        }
        around = (inner.trim_end() == "schedule:").then_some(depth);
    }
    found
}

/// The value behind a key, without its quotes and a comment.
fn value(text: &str) -> &str {
    let text = text.trim();
    if let Some(inner) = times::quoted(text) {
        return inner;
    }
    text.split(" #").next().unwrap_or(text).trim_end()
}

#[derive(Default)]
pub(super) struct Job<'t> {
    /// The folder that every step starts in, when the job says one.
    pub(super) folder: Option<&'t str>,
    /// The workflow that the job is, when it has no steps of its own.
    pub(super) calls: Option<(usize, &'t str)>,
    pub(super) steps: Vec<Step<'t>>,
}

impl Job<'_> {
    /// Where in the repository `path` of the job lies, and whether the checkouts show that.
    pub(super) fn here(&self, path: &str) -> (String, bool) {
        let unknown = (path.to_string(), false);
        let mut best: Option<(&str, bool)> = None;
        for step in &self.steps {
            let is_checkout = |(_, used): (usize, &str)| used.starts_with("actions/checkout");
            if !step.uses.is_some_and(is_checkout) {
                continue;
            }
            let Some(into) = join("", step.into.unwrap_or(".")) else {
                return unknown;
            };
            let Some(rest) = below(path, &into) else {
                continue;
            };
            // The deepest folder counts. Two in the same one leave open whose file it is.
            best = match best {
                Some((old, _)) if old.len() < rest.len() => best,
                Some((old, is_own)) if old.len() == rest.len() => {
                    Some((old, is_own && !step.is_other))
                }
                _ => Some((rest, !step.is_other)),
            };
        }
        best.map_or(unknown, |(rest, is_own)| match is_own {
            true => (rest.to_string(), true),
            false => (path.to_string(), false),
        })
    }
}

/// What of `path` stands behind `folder`.
fn below<'p>(path: &'p str, folder: &str) -> Option<&'p str> {
    if folder.is_empty() {
        return Some(path);
    }
    let rest = path.strip_prefix(folder)?;
    rest.strip_prefix('/').or(rest.is_empty().then_some(rest))
}

/// Whether `state` is the one that a schedule runs with: that of the main branch. A schedule has no
/// inputs and no pull request, so what they give is empty.
fn is_of_the_clock(state: &str) -> bool {
    let inner = state.strip_prefix("${{").and_then(|s| s.strip_suffix("}}"));
    let Some(inner) = inner else {
        return matches!(state, "" | "main" | "master");
    };
    let is_empty = |part: &str| {
        let part = part.trim();
        part.starts_with("inputs.")
            || (part.starts_with("github.event.") && !part.starts_with("github.event.repository."))
    };
    let mut parts = inner.split("||").skip_while(|part| is_empty(part));
    matches!(
        parts.next().unwrap_or_default().trim(),
        "" | "github.sha"
            | "github.ref"
            | "github.ref_name"
            | "github.event.repository.default_branch"
    )
}

/// One item under `steps:`.
#[derive(Default)]
pub(super) struct Step<'t> {
    pub(super) folder: Option<&'t str>,
    pub(super) uses: Option<(usize, &'t str)>,
    /// `with:` names another repository, or another state of this one.
    pub(super) is_other: bool,
    /// The folder that a checkout puts the files in.
    pub(super) into: Option<&'t str>,
    /// The files of the repository that an action is given.
    pub(super) files: Vec<(usize, &'t str)>,
    /// The lines of `run:`.
    pub(super) script: Vec<(usize, &'t str)>,
}

impl Step<'_> {
    fn builds_an_image(&self) -> bool {
        self.uses
            .is_some_and(|(_, used)| used.starts_with("docker/build-push-action"))
    }
}

/// Read by how deep the lines stand. What this doesn't know, it leaves out.
pub(super) fn jobs(text: &str) -> Vec<Job<'_>> {
    let mut jobs: Vec<Job<'_>> = Vec::new();
    let mut for_all: Option<&str> = None;
    // How deep `jobs:`' own keys, the list of steps, and an open script stand.
    let (mut in_jobs, mut of_job, mut of_list) = (false, None, None);
    let mut script: Option<usize> = None;
    for (line, i) in text.lines().zip(1..) {
        let inner = line.trim_start();
        let depth = line.len() - inner.len();
        if inner.is_empty() {
            continue;
        }
        if script.is_some_and(|key| depth > key) {
            let step = jobs.last_mut().and_then(|j| j.steps.last_mut());
            if let Some(step) = step {
                step.script.push((i, inner));
            }
            continue;
        }
        script = None;
        if inner.starts_with('#') {
            continue;
        }
        if depth == 0 {
            in_jobs = inner.starts_with("jobs:");
            continue;
        }
        if in_jobs && depth <= *of_job.get_or_insert(depth) {
            jobs.push(Job {
                folder: for_all,
                ..Job::default()
            });
            of_list = None;
            continue;
        }
        if inner.trim_end() == "steps:" {
            of_list = Some(None);
            continue;
        }
        let is_item = inner.starts_with("- ");
        if let (Some(list), true) = (of_list.as_mut(), is_item) {
            if depth <= *list.get_or_insert(depth) {
                if let Some(job) = jobs.last_mut() {
                    job.steps.push(Step::default());
                }
            }
        }
        let item = inner.strip_prefix("- ").unwrap_or(inner);
        let key_depth = depth + inner.len() - item.len();
        let Some((key, rest)) = item.trim_start().split_once(':') else {
            continue;
        };
        let written = value(rest);
        let job = jobs.last_mut();
        let step = job
            .and_then(|j| j.steps.last_mut())
            .filter(|_| of_list.is_some());
        match (key, step) {
            ("working-directory", Some(step)) => step.folder = Some(written),
            ("working-directory", None) => match jobs.last_mut() {
                Some(job) => job.folder = Some(written),
                None => for_all = Some(written),
            },
            ("uses", Some(step)) => step.uses = Some((i, written)),
            ("uses", None) => {
                if let Some(job) = jobs.last_mut() {
                    job.calls = Some((i, written));
                }
            }
            ("repository", Some(step)) => step.is_other = true,
            ("ref", Some(step)) => step.is_other |= !is_of_the_clock(written),
            ("path", Some(step)) => step.into = Some(written),
            ("file", Some(step)) if !written.contains('$') && step.builds_an_image() => {
                step.files.push((i, written));
            }
            // `acme/tools/scan.yml@main` lies in another repository.
            ("config-file", Some(step)) if !written.contains(['@', '$']) => {
                step.files.push((i, written));
            }
            ("run", Some(step)) => {
                if rest.trim_start().starts_with(['|', '>']) {
                    script = Some(key_depth);
                } else {
                    step.script.push((i, written));
                }
            }
            _ => {}
        }
    }
    jobs
}

/// `folder` and what a command names from there. `None` when that leaves the repository or holds a
/// part that only the run knows.
pub(super) fn join(folder: &str, more: &str) -> Option<String> {
    if more.starts_with(['/', '~']) || more.contains(['$', '*', '`', '{']) {
        return None;
    }
    let mut parts: Vec<&str> = folder.split('/').filter(|p| !p.is_empty()).collect();
    for part in more.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}
