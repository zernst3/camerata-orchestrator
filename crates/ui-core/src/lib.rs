//! `camerata-ui-core` — framework-agnostic UI logic and state for the cockpit.
//!
//! This crate owns the cockpit's pure logic, data shapes, and state transitions with NO dependency on
//! any rendering framework (RUST-HEADLESS-CORE-1). The Dioxus adapter crate (`camerata-ui`) depends on
//! it and renders its state; everything here is unit-testable with no VirtualDom.
//!
//! Extraction from `camerata-ui` is incremental (see the UI-core extraction notes);
//! modules are added here as each surface's logic moves over.

pub mod add_by_address;
pub mod adopt;
pub mod app_nav;
pub mod backend;
pub mod chat_router;
pub mod console_nav;
pub mod convention_view;
pub mod csv_cell;
pub mod decide_now;
pub mod decision_memory;
pub mod decision_queue;
pub mod decision_sync;
pub mod decisions;
pub mod designs;
pub mod det_tools;
pub mod draft_follow;
pub mod edits;
pub mod engine_check;
pub mod export_panel;
pub mod export_progress;
pub mod framework_refs;
pub mod git;
pub mod govdev;
pub mod headline;
pub mod held_tree;
pub mod help;
pub mod inspection_history;
pub mod inspection_settings;
pub mod inspection_strip;
pub mod inspection_views;
pub mod kept_text;
pub mod latest_read;
pub mod lenient;
pub mod long_text;
pub mod models;
pub mod order_preset;
pub mod outside_runs;
pub mod palette;
pub mod pane_context;
pub mod patterns;
pub mod product_export;
pub mod progress;
pub mod project_inspection;
pub mod project_menu;
pub mod project_search;
pub mod propose_failure;
pub mod provider_safety;
pub mod queue;
pub mod readiness;
pub mod review_settings;
pub mod review_stats;
pub mod review_timer;
pub mod rewrite_advisory;
pub mod rules;
pub mod run;
pub mod run_figures;
pub mod save_queue;
pub mod saved_inspections;
pub mod scan;
pub mod schedule;
pub mod sent_learnings;
pub mod settings_place;
pub mod source;
pub mod stack;
pub mod table_widths;
pub mod test_support;
pub mod transcript;
pub mod tree;
pub mod triage;
pub mod viewer;
pub mod viewer_find;
pub mod walkthrough;

#[cfg(test)]
mod person_words_tests;

#[cfg(test)]
mod limits_effort_tests;

#[cfg(test)]
mod major_problem_tests;
