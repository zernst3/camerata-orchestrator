//! The help text of the Inspection screen (work order C): what Checks to run, Run mode, Full
//! inspection and the Spend limit do, how the estimate is built, and how each finder runs. The
//! screen keeps one short line where an operator must act; everything longer is here, behind a
//! "?" button.

use camerata_api_types::project::{ProjectBackend, ProjectFinder};

use super::HelpTopic;

/// The ids of this area's topics.
pub const INSPECT_TOPIC_ID: &str = "inspect";
pub const CHECKS_TOPIC_ID: &str = "checks-to-run";
pub const RUN_MODE_TOPIC_ID: &str = "run-mode";
pub const FULL_INSPECTION_TOPIC_ID: &str = "full-inspection";
pub const SPEND_LIMIT_TOPIC_ID: &str = "spend-limit";
pub const ESTIMATE_TOPIC_ID: &str = "estimate";
pub const BACKEND_TOPIC_ID: &str = "backend";

fn topic(id: &'static str, title: &'static str, paragraphs: &[&str]) -> HelpTopic {
    HelpTopic {
        id,
        title,
        body: paragraphs.join("\n\n"),
    }
}

/// "This run": what pressing Inspect does, for the finder in effect.
pub fn inspect_topic(finder: ProjectFinder) -> HelpTopic {
    let how = match finder {
        ProjectFinder::Agent => {
            "The Agent finder reviews the code in pieces, each a live conversation, then makes \
             joints calls across the pieces. The finder stage is not batched. Group review, rule \
             fit judge, duplicate check and fix run as their own stages and are priced beside \
             the finder stage in the cost estimate."
        }
        ProjectFinder::Engine => {
            "The Engine finder checks the code rule by rule: the model checks it against only \
             the rules you ticked and also flags anything else worth a look, as advice. The \
             deterministic security rules for secrets, raw SQL and secret URLs run as the enforced \
             floor, unless Checks to run is set to AI review only."
        }
    };
    topic(
        INSPECT_TOPIC_ID,
        "This run",
        &[
            "The inspection checks the code against the rules you ticked above. When it ends \
             you review what it found and export the result.",
            how,
            "Every inspection runs on the server as a saved job. You can leave this screen and \
             come back. Run what remains can finish a run that stopped.",
        ],
    )
}

/// "Checks to run".
pub fn checks_topic() -> HelpTopic {
    topic(
        CHECKS_TOPIC_ID,
        "Checks to run",
        &[
            "All checks runs the deterministic checks and the AI review. This is the default.",
            "Deterministic checks only runs the always-on security floor and the mechanical \
             linters on your machine. It calls no model, so it costs nothing and is fast. The AI \
             review is skipped entirely. Use it for a quick check.",
            "AI review only runs the model against your ticked rules and skips the security \
             floor and the linters.",
        ],
    )
}

/// "Run mode" (Engine finder only).
pub fn run_mode_topic() -> HelpTopic {
    topic(
        RUN_MODE_TOPIC_ID,
        "Run mode",
        &[
            "Run mode decides how the Engine finder calls the model. It does not change what is \
             checked.",
            "Default runs the inspection as a Message Batch on the API backend, at half price, \
             with results when the whole batch is done. On the CLI backend it runs in real \
             time. Parallel runs rule batches at the same time in real time. Sequential runs \
             them one after another in real time, which is slower and gentlest on rate limits. \
             Large inspection is the same as Default. It is what the screen picks for a big or \
             multi-repo codebase.",
            "Batch always uses the Anthropic Message Batches API for a flat 50% discount on all \
             tokens. It needs the API backend and an Anthropic API key, added in the app or set as \
             ANTHROPIC_API_KEY. Results arrive asynchronously, in seconds to minutes and up to \
             24 hours on very large codebases.",
            "Whatever the mode, the inspection is saved on the server as a job, so you can leave \
             and watch findings arrive. Run what remains can finish it.",
        ],
    )
}

/// "Full inspection".
pub fn full_inspection_topic() -> HelpTopic {
    topic(
        FULL_INSPECTION_TOPIC_ID,
        "Full inspection",
        &[
            "The Agent finder always inspects every file, so the box is ticked and locked for \
             it.",
            "For the Engine finder, a second inspection by default reuses results for files that \
             did not change, so a small edit costs a fraction of a full run and the first \
             inspection of a project is always full. Tick Full inspection to inspect every file \
             again, for example after you change your rule selection or to refresh every \
             finding.",
        ],
    )
}

/// "Spend limit".
pub fn spend_limit_topic() -> HelpTopic {
    topic(
        SPEND_LIMIT_TOPIC_ID,
        "Spend limit",
        &[
            "Optional. The inspection stops between stages once its spend reaches this amount. \
             It says what did not run and marks the result incomplete. Blank means no limit.",
            "Work already started finishes, so a run can end about one stage over the limit. The \
             live cost panel shows the spend against the limit. Approve and continue lets you \
             go on from a pause.",
        ],
    )
}

/// How the estimate reads each stage's effort (#866), in both finders' forms of the topic.
const EFFORT_LINE: &str = "Each stage is priced at the effort set for it under Inspection stage \
     effort (Settings, This project, Limits), the same settings the run uses. A stage set above \
     its default may think more on every call, so its share of the figure rises; a stage set \
     below its default keeps its default share. When a saved limit cannot be read, the estimate \
     is not available, as the run would not start.";

/// "The cost estimate", for the finder in effect (and, for the Engine finder, the backend).
pub fn estimate_topic(finder: ProjectFinder, backend: ProjectBackend) -> HelpTopic {
    match finder {
        ProjectFinder::Agent => topic(
            ESTIMATE_TOPIC_ID,
            "The cost estimate",
            &[
                "The figure is the finder stage, the group review, the rule fit judge, the \
                 duplicate check and the fix stage. It is an estimate, not a quote.",
                "It is built from the size of each repository: its pieces and the counted lines in \
                 them (the lines the inspection reads, blank lines left out). Earlier runs show how much model work a piece of that size \
                 takes. The figure prices that work at the API prices of the Finder model you \
                 pick, so it changes with the model. When few earlier runs used that model, the \
                 figure rests on the runs of every model and the screen says why it is less certain: few earlier inspections used that model. \
                 A repository cut into two or more pieces also \
                 gets one joints call, which looks across the pieces.",
                "The stages after the finder are priced from the same plan, the way the Engine \
                 finder's figure prices them, over the number of problems the plan expects. A \
                 stage whose model has no list price, or a repository whose rules are not chosen \
                 yet, is named as not in the figure, never counted as free. When a duplicated \
                 code rule is ticked, its small clone judge is in the pre-flight's figure and \
                 not in this one.",
                EFFORT_LINE,
                "When the sizes cannot be read, the screen says the estimate is not available \
                 instead of showing a figure it cannot stand behind.",
            ],
        ),
        ProjectFinder::Engine => {
            let backend_line = match backend {
                ProjectBackend::Cli => {
                    "It is at API prices with prompt caching, as on the API backend, never at \
                     the CLI backend's own prices. The CLI backend cannot use the batch \
                     discount, so the figure is the real-time run's price. Switching to the API \
                     backend, with a key configured, lets the default mode use the batch \
                     discount."
                }
                _ => {
                    "It is at API prices. Prompt caching across batches keeps the input side \
                     down, so the real bill can land below this figure. The default mode runs as \
                     a batch, so the batch discount is in the figure."
                }
            };
            topic(
                ESTIMATE_TOPIC_ID,
                "The cost estimate",
                &[
                    "The figure is approximate. Output tokens, the problems found, dominate an \
                     inspection that finds a lot.",
                    backend_line,
                    "The deterministic security floor runs free. An incremental inspection bills \
                     only the files that changed since the last one, so it usually costs well \
                     below a whole-repository figure. Tick Full inspection to inspect everything. \
                     The deep tier, when it is on, adds about three extra whole-repository \
                     passes and dominates the figure.",
                    EFFORT_LINE,
                ],
            )
        }
    }
}

/// "Backend": where this project's AI calls run, and what each choice needs.
pub fn backend_topic() -> HelpTopic {
    topic(
        BACKEND_TOPIC_ID,
        "Backend",
        &[
            "The backend decides where every AI call this project makes runs: the inspection, \
             alternative recommendations, rescans and the governed dev loop.",
            "CLI runs on your Claude Code subscription and needs no key. API runs on the \
             Anthropic API and needs a saved Anthropic API key. It is the compliant, metered \
             chain for client code.",
            "If the API is chosen and no key is saved, the AI steps on this project do not run \
             until one is saved. The deterministic checks still run.",
        ],
    )
}

/// Every topic this file owns (the Engine and Agent forms of the two that differ).
pub fn topics() -> Vec<HelpTopic> {
    let mut all = vec![
        checks_topic(),
        run_mode_topic(),
        full_inspection_topic(),
        spend_limit_topic(),
        backend_topic(),
    ];
    for finder in [ProjectFinder::Agent, ProjectFinder::Engine] {
        all.push(inspect_topic(finder));
        for backend in [ProjectBackend::Cli, ProjectBackend::Api] {
            all.push(estimate_topic(finder, backend));
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_topic_has_a_title_a_body_and_the_button_name_the_standard_asks_for() {
        for t in topics() {
            assert!(!t.title.is_empty() && !t.body.is_empty(), "{}", t.id);
        }
        assert_eq!(checks_topic().button_label(), "About Checks to run");
        assert_eq!(run_mode_topic().button_label(), "About Run mode");
        assert_eq!(
            full_inspection_topic().button_label(),
            "About Full inspection"
        );
        assert_eq!(spend_limit_topic().button_label(), "About Spend limit");
        assert_eq!(
            inspect_topic(ProjectFinder::Agent).button_label(),
            "About This run"
        );
    }

    #[test]
    fn no_topic_has_a_dash_a_serial_comma_or_the_retired_verb() {
        for t in topics() {
            let text = format!("{} {}", t.title, t.body);
            assert!(!text.contains(['\u{2013}', '\u{2014}']), "{text}");
            assert!(!text.contains(", and "), "{text}");
            assert!(!text.to_lowercase().contains("audit"), "{text}");
        }
    }

    #[test]
    fn the_agent_topics_describe_the_agent_finder_and_never_the_engines_passes_or_batches() {
        let run = inspect_topic(ProjectFinder::Agent).body;
        assert!(
            run.contains("in pieces") && run.contains("joints calls"),
            "{run}"
        );
        assert!(run.contains("not batched"), "{run}");
        let est = estimate_topic(ProjectFinder::Agent, ProjectBackend::Cli).body;
        // The figure is every stage the plan can price (#891); what it cannot is named.
        assert!(
            est.contains(
                "the finder stage, the group review, the rule fit judge, the duplicate check and \
                 the fix stage"
            ),
            "{est}"
        );
        assert!(!est.contains("are extra"), "{est}");
        assert!(!est.contains("finder stage only"), "{est}");
        assert!(!est.contains("tokens") && !est.contains("passes"), "{est}");
        // The estimate prices the picked model, and says when it is less certain (#693, #715).
        assert!(
            est.contains("API prices of the Finder model you pick, so it changes with the model"),
            "{est}"
        );
        assert!(est.contains("less certain"), "{est}");
        assert!(!est.contains("not priced for"), "{est}");
    }

    #[test]
    fn both_estimate_topics_say_each_stage_is_priced_at_its_effort() {
        for finder in [ProjectFinder::Agent, ProjectFinder::Engine] {
            let est = estimate_topic(finder, ProjectBackend::Api).body;
            assert!(
                est.contains(
                    "Each stage is priced at the effort set for it under Inspection stage effort"
                ),
                "{est}"
            );
            assert!(!est.contains("does not change with"), "{est}");
        }
    }

    #[test]
    fn the_floor_sentence_matches_checks_to_run_and_no_range_is_promised() {
        let engine = inspect_topic(ProjectFinder::Engine).body;
        assert!(!engine.contains("always run"), "{engine}");
        assert!(
            engine.contains("unless Checks to run is set to AI review only"),
            "{engine}"
        );
        let est = estimate_topic(ProjectFinder::Agent, ProjectBackend::Cli).body;
        assert!(!est.contains("0.6") && !est.contains("most"), "{est}");
    }

    #[test]
    fn the_engine_estimate_text_follows_the_backend() {
        let cli = estimate_topic(ProjectFinder::Engine, ProjectBackend::Cli).body;
        let api = estimate_topic(ProjectFinder::Engine, ProjectBackend::Api).body;
        assert!(cli.contains("CLI backend") && !api.contains("CLI backend"));
        assert!(api.contains("Prompt caching"));
    }

    /// GitHub #336: the Engine figure is at API prices on either backend, so the help never
    /// says it is priced for the CLI backend or that the CLI backend gets no caching discount.
    #[test]
    fn the_engine_estimate_help_says_api_prices_on_either_backend() {
        for backend in [ProjectBackend::Cli, ProjectBackend::Api] {
            let est = estimate_topic(ProjectFinder::Engine, backend).body;
            assert!(est.contains("at API prices"), "{backend:?}: {est}");
            assert!(!est.contains("priced for the CLI backend"), "{est}");
            assert!(!est.contains("no cross-call caching discount"), "{est}");
        }
        let cli = estimate_topic(ProjectFinder::Engine, ProjectBackend::Cli).body;
        assert!(cli.contains("real-time run"), "{cli}");
        let api = estimate_topic(ProjectFinder::Engine, ProjectBackend::Api).body;
        assert!(api.contains("batch discount"), "{api}");
    }

    /// The Agent finder's figure is sized on the counted lines in its pieces (blank lines left
    /// out, as everywhere else in the product), and the help says so instead of "lines of code".
    #[test]
    fn the_agent_estimate_help_says_which_lines_it_is_sized_on() {
        let est = estimate_topic(ProjectFinder::Agent, ProjectBackend::Api).body;
        assert!(!est.contains("lines of code"), "{est}");
        assert!(est.contains("counted lines"), "{est}");
        assert!(est.contains("blank lines left out"), "{est}");
        assert!(!est.contains("blank lines included"), "{est}");
    }
}
