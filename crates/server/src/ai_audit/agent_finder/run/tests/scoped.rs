//! #422: a run over chosen files. Made-up code in a repository of its own, and a stand-in for the
//! reviewer; no model is called.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::super::super::brief_text::NOT_SHOWN;
use super::super::super::room::NOT_SHOWN_PATH;
use super::super::scoped::*;
use super::scoped_questions::question;
use super::*;
use crate::ai_audit::UsageMeter;
use crate::feature_flags::FeatureFlags;
use crate::llm::BackendResolution;
use crate::onboard::scope::RepoScope;
use crate::reinspection::changed::Reason;
use crate::reinspection::earlier::CommitId;
use crate::test_git::git;
pub(super) use crate::test_git::write_file as put;
use camerata_api_types::features::Feature;

/// A made-up repository with everything in one commit.
pub(super) struct Project {
    pub dir: tempfile::TempDir,
    pub commit: CommitId,
}

impl Project {
    pub fn with(files: &[(String, String)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        for (path, text) in files {
            put(dir.path(), path, text);
        }
        git(dir.path(), &["init", "-q", "-b", "main"]);
        let commit = commit_all(dir.path());
        Self { dir, commit }
    }

    /// Forty files in four folders, each with five lines.
    pub fn of_forty() -> Self {
        let files: Vec<_> = (0..40)
            .map(|n| (format!("src/part{}/f{n:02}.rs", n / 10), rust_file(5)))
            .collect();
        Self::with(&files)
    }
}

pub(super) fn commit_all(root: &Path) -> CommitId {
    CommitId::new(&crate::test_git::commit_all(root, "work")).unwrap()
}

/// What one call was given.
#[derive(Debug, Clone)]
pub(super) struct Call {
    pub owed: Vec<String>,
    pub extra: Vec<String>,
    pub served: Vec<String>,
    pub brief: String,
    pub not_shown: Option<String>,
}

/// A stand-in that reads what it owes, reports the problems it is told about and answers every
/// rule. What it should do otherwise is set on it.
#[derive(Default)]
pub(super) struct Reviewer {
    /// A problem on this line of this file, reported by the part that owes the file.
    pub problems: Vec<(String, usize)>,
    /// A problem each part notes in a file that isn't its own.
    pub notes: Vec<(String, usize)>,
    /// More answers about rules, beside the two every part gives.
    pub also: Vec<Value>,
    /// Files every part opens for context.
    pub opens: Vec<String>,
    /// Files it never opens by itself.
    pub skips: Vec<String>,
    /// Files of which it reads only the first two lines.
    pub partly: Vec<String>,
    /// A rule it never answers.
    pub silent_on: Option<String>,
    /// Files the call between the parts opens.
    pub joints_open: Vec<String>,
    /// How the part that owes the file ends.
    pub stops: Option<(String, AgentStop)>,
    /// The first attempts at the part that owes the file name a path outside their room: how many.
    /// The look between the parts goes by the name "joints".
    pub leaves: Option<(String, usize)>,
    /// How a turn after the first ends.
    pub again: Option<AgentStop>,
    /// What it writes about the questions: first, and when it is asked again.
    pub answers: Vec<Value>,
    pub answers_again: Vec<Value>,
    pub questions_stop: Option<AgentStop>,
    pub cost: f64,
    pub calls: Mutex<Vec<Call>>,
}

impl Reviewer {
    pub fn finds(path: &str, line: usize) -> Self {
        Self {
            problems: vec![(path.to_string(), line)],
            ..Self::default()
        }
    }

    pub fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }

    /// The files each part owed, without the calls that owe none.
    pub fn owed(&self) -> Vec<String> {
        let calls = self.calls();
        let mut owed: Vec<String> = calls
            .into_iter()
            .filter(|c| c.extra.is_empty())
            .flat_map(|c| c.owed)
            .collect();
        owed.sort();
        owed
    }

    /// Whether this attempt, the latest call, is one of those that name a path outside the room.
    fn leaves_now(&self, room: &Room) -> bool {
        let Some((of, times)) = &self.leaves else {
            return false;
        };
        let is_it = |owed: &[String], extra: &[String]| match of.as_str() {
            "joints" => !extra.is_empty() && !extra.iter().any(|f| f.contains("questions")),
            path => extra.is_empty() && owed.iter().any(|p| p == path),
        };
        let calls = self.calls();
        let tried = calls.iter().filter(|c| is_it(&c.owed, &c.extra)).count();
        is_it(room.piece_files(), &room.extra_files()) && tried <= *times
    }

    fn acting(&self, room: &Room) -> ScriptedAgent {
        let texts: HashMap<String, String> = room.file_pairs().into_iter().collect();
        let whole =
            |path: &String| read_all(path, texts.get(path).map_or(1, |t| t.lines().count()));
        let is_questions = room.extra_files().iter().any(|f| f.contains("questions"));
        let agent = if is_questions {
            let mut steps: Vec<ScriptStep> = room
                .piece_files()
                .iter()
                .chain(&self.opens)
                .filter(|p| !self.skips.contains(p))
                .map(whole)
                .collect();
            steps.push(out("answers-1.json", &Value::Array(self.answers.clone())));
            let stop = self.questions_stop.clone().unwrap_or(AgentStop::Finished);
            let again = vec![out(
                "answers-2.json",
                &Value::Array(self.answers_again.clone()),
            )];
            ScriptedAgent::new(steps).with_stop(stop).with_again(again)
        } else if !room.extra_files().is_empty() {
            let mut steps: Vec<ScriptStep> = self.joints_open.iter().map(whole).collect();
            steps.push(out("problems-1.json", &json!([])));
            steps.push(out("leads-answers.json", &json!([])));
            ScriptedAgent::new(steps)
        } else {
            self.part(room, &texts, &whole)
        };
        let agent = match self.leaves_now(room) {
            true => agent.with_stop(super::second_attempt::outside()),
            false => agent,
        };
        agent.with_usage(usage(self.cost))
    }

    fn part(
        &self,
        room: &Room,
        texts: &HashMap<String, String>,
        whole: &dyn Fn(&String) -> ScriptStep,
    ) -> ScriptedAgent {
        let owed = room.piece_files();
        let read: Vec<&String> = owed.iter().filter(|p| !self.skips.contains(p)).collect();
        let mut steps: Vec<ScriptStep> = read
            .iter()
            .map(|p| match self.partly.contains(p) {
                true => read_all(p, 2),
                false => whole(p),
            })
            .collect();
        steps.extend(self.opens.iter().map(whole));
        let mine = self.problems.iter().filter(|(p, _)| owed.contains(p));
        let problems: Vec<Value> = (1u32..)
            .zip(mine)
            .map(|(n, (path, line))| {
                let code = texts[path].lines().nth(line - 1).unwrap();
                problem(n, path, *line, "high", code)
            })
            .collect();
        let at = read.first().map_or(&owed[0], |p| *p);
        let numbers: Vec<usize> = (1..=problems.len()).collect();
        let second = if numbers.is_empty() {
            answer_clean("SEC-TWO-1", at, 1)
        } else {
            json!({"rule": "SEC-TWO-1", "answer": "problems", "problems": numbers})
        };
        let cited: Vec<Value> = numbers
            .iter()
            .map(|n| json!({"n": n, "rule": "SEC-TWO-1"}))
            .collect();
        let mut answers = vec![answer_clean("ARCH-ONE-1", at, 1), second];
        answers.extend(self.also.iter().cloned());
        let silent = |a: &Value| self.silent_on.as_deref() == a["rule"].as_str();
        answers.retain(|a| !silent(a));
        steps.extend(full_script(&[], problems, cited, answers));
        let notes: Vec<Value> = self
            .notes
            .iter()
            .map(|(path, line)| json!({"path": path, "line": line, "what": "The caller is not checked."}))
            .collect();
        steps.push(out("leads.json", &Value::Array(notes)));
        let stop = match &self.stops {
            Some((path, stop)) if owed.contains(path) => stop.clone(),
            _ => AgentStop::Finished,
        };
        let again = self.again.clone().unwrap_or(AgentStop::Finished);
        ScriptedAgent::new(steps)
            .with_stop(stop)
            .with_again_stop(again)
    }
}

#[async_trait::async_trait]
impl PieceAgent for Reviewer {
    async fn run(&self, room: &Room, brief: &str, l: &PieceLimits) -> anyhow::Result<AgentRun> {
        self.calls.lock().unwrap().push(Call {
            owed: room.piece_files().to_vec(),
            extra: room.extra_files().to_vec(),
            served: room.context_files().to_vec(),
            brief: brief.to_string(),
            not_shown: room.read(NOT_SHOWN_PATH, 1, 1_000).ok().map(|p| p.text),
        });
        self.acting(room).run(room, brief, l).await
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.acting(room).follow_up(room, prior, turn, limits).await
    }
}

/// A model nobody may call.
struct NoModel;

#[async_trait::async_trait]
impl crate::llm::LlmPort for NoModel {
    async fn complete(&self, _: crate::llm::LlmRequest) -> anyhow::Result<crate::llm::LlmResponse> {
        panic!("a model was called")
    }

    async fn complete_streaming(
        &self,
        _: crate::llm::LlmRequest,
        _: &mut (dyn for<'t> FnMut(&'t str) + Send),
    ) -> anyhow::Result<crate::llm::LlmResponse> {
        panic!("a model was called")
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// A request over a project, with what a test wants to be different.
pub(super) struct Ask {
    pub folder: PathBuf,
    pub commit: CommitId,
    pub chosen: Vec<ChosenFile>,
    pub questions: Vec<Question>,
    pub rules: Vec<AuditRule>,
    pub corpus: camerata_rules::RuleSet,
    pub library: String,
    pub chosen_options: HashMap<String, String>,
    pub standards: std::collections::BTreeMap<String, String>,
    pub controls: RunControls,
    pub checkpoints: Option<PathBuf>,
    pub caller: Caller,
    pub on: bool,
    pub backend: BackendResolution,
}

pub(super) fn chosen(paths: &[&str]) -> Vec<ChosenFile> {
    paths
        .iter()
        .map(|p| ChosenFile {
            path: p.to_string(),
            reason: Reason::Changed,
        })
        .collect()
}

impl Ask {
    pub fn over(project: &Project, paths: &[&str]) -> Self {
        Self {
            folder: project.dir.path().to_path_buf(),
            commit: project.commit.clone(),
            chosen: chosen(paths),
            questions: Vec::new(),
            rules: rules(),
            corpus: corpus(),
            library: "made-up library 1".to_string(),
            chosen_options: HashMap::new(),
            standards: Default::default(),
            controls: RunControls {
                finder: super::super::super::FinderChoice::Agent,
                ..RunControls::default()
            },
            checkpoints: None,
            caller: Caller {
                kind: CallerKind::ChangedCode,
                id: CallerId("november".to_string()),
            },
            on: true,
            backend: BackendResolution::Api,
        }
    }

    pub async fn run(&self, reviewer: &Arc<Reviewer>) -> Result<ScopedResult, Refused> {
        self.run_on(
            reviewer,
            &Arc::new(UsageMeter::with_controls(self.controls.clone())),
        )
        .await
    }

    pub async fn run_on(
        &self,
        reviewer: &Arc<Reviewer>,
        meter: &Arc<UsageMeter>,
    ) -> Result<ScopedResult, Refused> {
        let mut flags = FeatureFlags::default();
        flags.set(Feature::InspectChangedCode, self.on);
        let request = ScopedRequest {
            flags: &flags,
            repo: REPO,
            tree: Tree {
                folder: self.folder.clone(),
                commit: self.commit.clone(),
                excluded: RepoScope::none(),
            },
            chosen: &self.chosen,
            rules: Rules {
                rules: &self.rules,
                corpus: &self.corpus,
                library: self.library.clone(),
                chosen_options: self.chosen_options.clone(),
                standards: self.standards.clone(),
            },
            questions: &self.questions,
            llm: &NoModel,
            backend: &self.backend,
            meter,
            setup: None,
            checkpoints: self.checkpoints.clone(),
            caller: self.caller.clone(),
        };
        let agent: Arc<dyn PieceAgent> = reviewer.clone();
        super::super::with_agent_override(agent, run_scoped(request)).await
    }
}

const FOUR: [&str; 4] = [
    "src/part0/f03.rs",
    "src/part1/f11.rs",
    "src/part1/f12.rs",
    "src/part3/f39.rs",
];

#[tokio::test]
async fn four_chosen_files_of_forty_are_all_that_is_owed() {
    let project = Project::of_forty();
    let reviewer = Arc::new(Reviewer::finds(FOUR[1], 2));
    let result = Ask::over(&project, &FOUR).run(&reviewer).await.unwrap();

    assert_eq!(reviewer.owed(), FOUR);
    let owed: Vec<&str> = result
        .coverage
        .iter()
        .flat_map(|c| c.files.keys().map(String::as_str))
        .collect();
    assert_eq!(owed.len(), 4, "{owed:?}");
    assert_eq!(result.files.len(), 4);
    assert!(
        result.files.iter().all(|f| f.read == Read::InFull),
        "{:?}",
        result.files
    );
    assert_eq!(result.rows.len(), 1, "{:?}", result.rows);
    assert_eq!(
        (result.rows[0].path.as_str(), result.rows[0].line),
        (FOUR[1], 2)
    );
    assert!(result.is_complete(), "{:?}", result.failed);
    assert_eq!(result.commit, project.commit);
    assert_eq!(result.library, "made-up library 1");
    for call in reviewer.calls() {
        assert_eq!(
            call.owed.len() + call.served.len(),
            40,
            "every file can be opened"
        );
        assert!(call
            .brief
            .contains("only part of the repository is reviewed"));
    }
}

#[tokio::test]
async fn a_file_opened_for_context_is_named_and_covers_nothing() {
    let project = Project::of_forty();
    let reviewer = Arc::new(Reviewer {
        opens: vec!["src/part2/f20.rs".to_string()],
        ..Reviewer::default()
    });
    let result = Ask::over(&project, &FOUR).run(&reviewer).await.unwrap();
    assert_eq!(result.context_read, ["src/part2/f20.rs"]);
    assert_eq!(result.files.len(), 4);
    assert!(result
        .coverage
        .iter()
        .all(|c| !c.files.contains_key("src/part2/f20.rs")));
    assert!(result.is_complete());
}

#[tokio::test]
async fn a_file_opened_between_the_parts_is_named_too() {
    let project = Project::of_forty();
    let mut ask = Ask::over(&project, &FOUR);
    ask.controls.finder_force_pieces = Some(2);
    let reviewer = Arc::new(Reviewer {
        joints_open: vec!["src/part2/f27.rs".to_string(), FOUR[0].to_string()],
        ..Reviewer::default()
    });
    let result = ask.run(&reviewer).await.unwrap();
    assert_eq!(result.context_read, ["src/part2/f27.rs"]);
    assert!(result.is_complete(), "{:?}", result.failed);
}

#[tokio::test]
async fn a_problem_in_a_file_nobody_chose_is_set_apart_and_no_row() {
    let project = Project::of_forty();
    let reviewer = Arc::new(Reviewer {
        problems: vec![(FOUR[0].to_string(), 1)],
        notes: vec![("src/part2/f20.rs".to_string(), 3)],
        ..Reviewer::default()
    });
    let result = Ask::over(&project, &FOUR[..1])
        .run(&reviewer)
        .await
        .unwrap();
    assert_eq!(result.rows.len(), 1);
    assert_eq!(result.rows[0].path, FOUR[0]);
    let outside: Vec<_> = result
        .set_apart
        .outside
        .iter()
        .map(|r| (r.path.as_str(), r.line))
        .collect();
    assert_eq!(outside, [("src/part2/f20.rs", 3)]);
}

#[tokio::test]
async fn a_file_the_reviewer_skips_is_sent_to_it_or_reported_as_not_read() {
    let project = Project::of_forty();
    let sent = Arc::new(Reviewer {
        skips: vec![FOUR[3].to_string()],
        ..Reviewer::default()
    });
    let result = Ask::over(&project, &FOUR).run(&sent).await.unwrap();
    assert_eq!(result.files[3].read, Read::SentAgain);
    assert!(result.is_complete(), "{:?}", result.failed);

    let not_sent = Arc::new(Reviewer {
        skips: vec![FOUR[3].to_string()],
        again: Some(AgentStop::TurnLimit("60 turns".to_string())),
        ..Reviewer::default()
    });
    let result = Ask::over(&project, &FOUR).run(&not_sent).await.unwrap();
    assert!(
        matches!(result.files[3].read, Read::NotRead(_)),
        "{:?}",
        result.files[3]
    );
    assert!(!result.is_complete());
    let not_read: Vec<_> = result.not_read().map(|f| f.path.as_str()).collect();
    assert_eq!(not_read, [FOUR[3]]);
}

#[tokio::test]
async fn a_file_read_in_part_names_its_lines_and_is_not_whole() {
    let project = Project::of_forty();
    let reviewer = Arc::new(Reviewer {
        partly: vec![FOUR[3].to_string()],
        again: Some(AgentStop::TurnLimit("60 turns".to_string())),
        ..Reviewer::default()
    });
    let result = Ask::over(&project, &FOUR).run(&reviewer).await.unwrap();
    assert_eq!(result.files[3].read, Read::InPart(vec![(1, 2)]));
    let not_read: Vec<_> = result.not_read().map(|f| f.path.as_str()).collect();
    assert_eq!(not_read, [FOUR[3]]);
    assert!(!result.is_complete());
    // Also when nothing else says so.
    let only_the_file = ScopedResult {
        failed: Vec::new(),
        ..result
    };
    assert!(!only_the_file.is_complete());
}

#[tokio::test]
async fn a_rule_nobody_answers_leaves_the_run_incomplete_although_every_file_was_read() {
    let project = Project::of_forty();
    let reviewer = Arc::new(Reviewer {
        silent_on: Some("SEC-TWO-1".to_string()),
        ..Reviewer::default()
    });
    let result = Ask::over(&project, &FOUR).run(&reviewer).await.unwrap();
    assert!(result.files.iter().all(|f| f.read == Read::InFull));
    let open: Vec<_> = result
        .parts
        .iter()
        .flat_map(|p| &p.rules)
        .filter(|r| r.outcome == RuleOutcome::Open)
        .map(|r| r.rule_id.as_str())
        .collect();
    assert_eq!(open, ["SEC-TWO-1"]);
    assert!(!result.rules_left_open.is_empty());
    assert!(!result.is_complete());
}

/// The comparison of the app with its server has no step here that would read the lists.
#[tokio::test]
async fn the_lists_of_a_full_inspection_are_not_asked_for() {
    let project = Project::of_forty();
    let mut ask = Ask::over(&project, &FOUR);
    let without = Arc::new(Reviewer::default());
    ask.run(&without).await.unwrap();
    ask.controls.compare_app_and_server = true;
    let with = Arc::new(Reviewer::default());
    ask.run(&with).await.unwrap();
    assert_eq!(with.calls()[0].brief, without.calls()[0].brief);
}

#[tokio::test]
async fn a_chosen_file_that_cannot_be_read_is_named_and_leaves_the_run_incomplete() {
    let project = Project::of_forty();
    let root = project.dir.path();
    std::fs::write(root.join("src/part0/raw.rs"), [0u8, 159, 146, 150, 0, 1]).unwrap();
    put(root, "src/part0/huge.rs", &"let a = 1;\n".repeat(120_000));
    put(root, "node_modules/lib/index.js", "module.exports = 1;\n");
    let project = Project {
        commit: commit_all(root),
        dir: project.dir,
    };
    let paths = [
        FOUR[0],
        "src/part0/raw.rs",
        "src/part0/huge.rs",
        "node_modules/lib/index.js",
        "src/gone.rs",
    ];
    let reviewer = Arc::new(Reviewer::default());
    let result = Ask::over(&project, &paths).run(&reviewer).await.unwrap();
    assert_eq!(reviewer.owed(), [FOUR[0]]);
    assert_eq!(result.files[0].read, Read::InFull);
    let why: Vec<&str> = result.files[1..]
        .iter()
        .map(|f| match &f.read {
            Read::NotRead(why) => why.as_str(),
            other => panic!("{}: {other:?}", f.path),
        })
        .collect();
    assert!(why.iter().all(|w| !w.is_empty()), "{why:?}");
    assert_eq!(why[2], crate::onboard::count::NOT_OWN_CODE);
    assert_eq!(why[3], "The commit does not hold this file.");
    assert!(!result.is_complete());
}

#[tokio::test]
async fn another_checkout_gives_the_same_run_and_two_runs_at_once_stay_apart() {
    let project = Project::of_forty();
    let place = tempfile::tempdir().unwrap();
    let other = place.path().join("checkout");
    let sha = project.commit.as_str().to_string();
    git(
        project.dir.path(),
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            other.to_str().unwrap(),
            &sha,
        ],
    );
    // The other checkout moves on to a fix of its own.
    put(&other, FOUR[0], "fn item_1() { checked(1); }\n");
    let fixed = commit_all(&other);

    let (kept_a, kept_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut a = Ask::over(&project, &FOUR);
    a.checkpoints = Some(kept_a.path().to_path_buf());
    let mut b = Ask::over(&project, &FOUR[..1]);
    b.folder = other;
    b.commit = fixed.clone();
    b.caller = Caller {
        kind: CallerKind::FixCheck,
        id: CallerId("fix-7".to_string()),
    };
    b.checkpoints = Some(kept_b.path().to_path_buf());
    let one = Arc::new(Reviewer::finds(FOUR[0], 5));
    let two = Arc::new(Reviewer::finds(FOUR[0], 1));
    let (a, b) = tokio::join!(a.run(&one), b.run(&two));
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!((a.rows[0].line, a.files.len()), (5, 4));
    assert_eq!((b.rows[0].line, b.files.len()), (1, 1));
    assert_eq!(b.commit, fixed);
    assert!(a.is_complete() && b.is_complete());
    let keys = |r: &ScopedResult| r.parts.iter().map(|p| p.key.clone()).collect::<Vec<_>>();
    assert!(
        keys(&a).iter().all(|k| k.contains("changed:november:")),
        "{:?}",
        keys(&a)
    );
    assert!(
        keys(&b).iter().all(|k| k.contains("fix-check:fix-7:")),
        "{:?}",
        keys(&b)
    );
}

#[tokio::test]
async fn nothing_is_run_when_the_request_cannot_be_met() {
    let project = Project::of_forty();
    let reviewer = Arc::new(Reviewer::default());
    let ask = || Ask::over(&project, &FOUR);

    let mut off = ask();
    off.on = false;
    assert_eq!(off.run(&reviewer).await.unwrap_err(), Refused::SwitchedOff);

    let mut blocked = ask();
    blocked.backend = BackendResolution::Blocked {
        message: "There is no key.".to_string(),
    };
    let why = blocked.run(&reviewer).await.unwrap_err();
    assert_eq!(why.to_string(), "There is no key.");

    let mut empty = ask();
    empty.chosen.clear();
    assert_eq!(
        empty.run(&reviewer).await.unwrap_err(),
        Refused::NothingAsked
    );

    let mut twice = ask();
    twice.chosen.extend(chosen(&FOUR[..1]));
    let why = twice.run(&reviewer).await.unwrap_err();
    assert_eq!(why, Refused::ChosenTwice(FOUR[0].to_string()));

    let mut spent = ask();
    spent.controls.max_cost_usd = Some(1.0);
    spent.controls.stored_spend_usd = 2.0;
    assert_eq!(
        spent.run(&reviewer).await.unwrap_err(),
        Refused::LimitReached
    );

    let mut no_price = ask();
    no_price.controls.max_cost_usd = Some(1.0);
    no_price.controls.finder_model = Some("a-model-without-a-price".to_string());
    let why = no_price.run(&reviewer).await.unwrap_err();
    assert!(matches!(why, Refused::LimitNotEnforceable(_)), "{why}");

    let mut other = ask();
    other.commit = CommitId::new(&"a".repeat(40)).unwrap();
    let why = other.run(&reviewer).await.unwrap_err();
    assert!(
        matches!(why, Refused::Tree(TreeRefused::OtherCommit { .. })),
        "{why}"
    );

    put(project.dir.path(), FOUR[2], "fn edited() {}\n");
    put(project.dir.path(), "src/new.rs", "fn new() {}\n");
    let why = ask().run(&reviewer).await.unwrap_err();
    let changed = vec!["src/new.rs".to_string(), FOUR[2].to_string()];
    assert_eq!(why, Refused::Tree(TreeRefused::NotCommitted(changed)));

    let nowhere = tempfile::tempdir().unwrap();
    let mut no_commit = ask();
    no_commit.folder = nowhere.path().to_path_buf();
    assert_eq!(
        no_commit.run(&reviewer).await.unwrap_err(),
        TreeRefused::NoCommit.into()
    );

    assert!(reviewer.calls().is_empty(), "the reviewer was never asked");
}

/// Neither a run nor a question goes ahead over a folder in which a source file was replaced.
#[tokio::test]
async fn a_replaced_file_nobody_chose_stops_the_run() {
    let project = Project::of_forty();
    let replaced = "src/part2/f20.rs";
    let at = project.dir.path().join(replaced);
    std::fs::remove_file(&at).unwrap();
    std::fs::create_dir(&at).unwrap();
    let reviewer = Arc::new(Reviewer::default());
    let why = Ask::over(&project, &FOUR).run(&reviewer).await.unwrap_err();
    let named = vec![replaced.to_string()];
    assert_eq!(why, Refused::Tree(TreeRefused::NotCommitted(named)));
    assert!(reviewer.calls().is_empty());
}

#[tokio::test]
async fn a_changed_file_no_inspection_reads_does_not_stop_the_run() {
    let project = Project::of_forty();
    put(project.dir.path(), "target/out.o", "binary");
    put(project.dir.path(), "node_modules/x/i.js", "x\n");
    let reviewer = Arc::new(Reviewer::default());
    let result = Ask::over(&project, &FOUR).run(&reviewer).await.unwrap();
    assert!(result.is_complete());
}

/// Every place of the one changed file follows the way the rest of the project does not. Counted
/// over the changed files it would be the convention.
#[tokio::test]
async fn the_standard_of_a_rule_comes_from_the_request_and_never_from_a_few_files() {
    const WAYS: &str = "ARCH-WAYS-1";
    let project = Project::of_forty();
    let places: Vec<Value> = (1..=5)
        .map(|line| json!({"path": FOUR[0], "line": line}))
        .collect();
    let answer = json!({
        "rule": WAYS, "answer": "clean", "places": [places[0]],
        "options": [{"id": "new", "count": 5, "places": places}]
    });
    let reviewer = || {
        Arc::new(Reviewer {
            also: vec![answer.clone()],
            ..Reviewer::default()
        })
    };
    let mut ask = Ask::over(&project, &FOUR[..1]);
    let mut rule = camerata_rules::bare_rule(WAYS, "universal");
    rule.kind = Some(camerata_rules::RuleKind::Decision);
    rule.default_option = Some("old".to_string());
    rule.options = ["old", "new"]
        .map(|id| camerata_rules::RuleOption {
            id: id.to_string(),
            label: format!("The {id} way"),
            directive: format!("Do it the {id} way."),
            why: "One way is easier to read.".to_string(),
            remediation: None,
            finding_headline: None,
            finding_detail: None,
            escalation: None,
            effort: None,
            violates: false,
        })
        .to_vec();
    ask.corpus.push(rule);
    ask.rules.push(AuditRule::new(WAYS, "Do it one way."));

    let open = ask.run(&reviewer()).await.unwrap();
    assert!(
        open.rows.is_empty(),
        "nobody set a standard: {:?}",
        open.rows
    );
    assert_eq!(open.conventions.len(), 1);
    assert_eq!(open.conventions[0].observed_option_id, None);

    ask.standards.insert(WAYS.to_string(), "old".to_string());
    let held = ask.run(&reviewer()).await.unwrap();
    let lines: Vec<usize> = held.rows.iter().map(|r| r.line).collect();
    assert_eq!(lines, [1, 2, 3, 4, 5], "{:?}", held.rows);
    assert!(held.rows.iter().all(|r| r.rule_id == WAYS));
}

/// The caller stores the result; nothing in the project's folder or beside the named checkpoint
/// folder is written.
#[tokio::test]
async fn the_run_writes_its_checkpoints_and_nothing_else() {
    let project = Project::of_forty();
    let state = tempfile::tempdir().unwrap();
    put(state.path(), "inspections/current.json", "{\"rows\":[1,2]}");
    let kept = state.path().join("changed/november");
    std::fs::create_dir_all(&kept).unwrap();
    let mut ask = Ask::over(&project, &FOUR);
    ask.checkpoints = Some(kept.clone());
    let reviewer = Arc::new(Reviewer::finds(FOUR[0], 1));
    ask.run(&reviewer).await.unwrap();

    assert_eq!(git(project.dir.path(), &["status", "--porcelain"]), "");
    let current = std::fs::read_to_string(state.path().join("inspections/current.json")).unwrap();
    assert_eq!(current, "{\"rows\":[1,2]}");
    let beside = |dir: &Path| std::fs::read_dir(dir).unwrap().count();
    assert_eq!(
        (
            beside(state.path()),
            beside(&state.path().join("inspections"))
        ),
        (2, 1)
    );
    assert!(
        beside(&kept) > 0,
        "the finished parts are kept where the caller said"
    );
}

/// The reviewer sees a list of files without the lockfile, so it is told that there is one. What
/// only this machine has is not in the repository.
#[tokio::test]
async fn every_call_is_given_the_names_of_the_files_it_is_not_shown() {
    let mut project = Project::of_forty();
    put(project.dir.path(), "Cargo.lock", "version = 4\n");
    project.commit = commit_all(project.dir.path());
    put(project.dir.path(), "web/yarn.lock", "# yarn lockfile v1\n");
    put(
        project.dir.path(),
        "target/debug/build.rs",
        "fn made() {}\n",
    );
    let mut ask = Ask::over(&project, &FOUR);
    ask.questions = vec![question("p-1", FOUR[0], 3)];
    ask.controls.finder_force_pieces = Some(2);
    let reviewer = Arc::new(Reviewer::default());
    ask.run(&reviewer).await.unwrap();
    let calls = reviewer.calls();
    let extra = calls.iter().filter(|c| !c.extra.is_empty()).count();
    assert!(extra >= 2 && calls.len() > extra, "{}", calls.len());
    for call in calls {
        let names = call.not_shown.expect("the names are in the room");
        assert!(
            names.contains("Lockfiles (1):") && names.contains("  Cargo.lock"),
            "{names}"
        );
        assert!(
            !names.contains("yarn.lock") && !names.contains("target"),
            "{names}"
        );
        assert!(call.brief.contains(NOT_SHOWN), "{}", call.brief);
    }
}
