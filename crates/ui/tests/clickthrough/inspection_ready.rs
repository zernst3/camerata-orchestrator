//! #1193: the Inspection ready click-throughs (epic #1190, section B) for the steps that already
//! work: A2 to A9. Each walks its step as the operator does on the whole-app harness (#757) and
//! asserts what the screen shows at each point, with the fake agent driver (the recorded
//! judgments of the zero-token rehearsal): no model is ever called.
//!
//! One file per step. Navigation shared by more than one step lives in `inspection_steps.rs`
//! (`Stack::create_project`, `Stack::open_preflight`) and `site_detail.rs`
//! (`Stack::open_site_detail`), never copied here.

#[path = "inspection_ready/create_project.rs"]
mod create_project;

#[path = "inspection_ready/settings.rs"]
mod settings;

#[path = "inspection_ready/preflight.rs"]
mod preflight;

#[path = "inspection_ready/suggested_limit.rs"]
mod suggested_limit;

#[path = "inspection_ready/stop_resume.rs"]
mod stop_resume;

#[path = "inspection_ready/triage.rs"]
mod triage;

#[path = "inspection_ready/pane_holds_still.rs"]
mod pane_holds_still;

#[path = "inspection_ready/export.rs"]
mod export;

#[path = "inspection_ready/export_after_run.rs"]
mod export_after_run;

#[path = "inspection_ready/detail_settle.rs"]
mod detail_settle;
