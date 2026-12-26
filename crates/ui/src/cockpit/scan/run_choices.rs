//! What the operator chose for the next inspection, kept for each project while the app is open.
//!
//! The Inspection screen is taken down whenever another screen opens. The choices used to go with
//! it, so a spend limit that was typed in read "no limit" again on the way back, without a word.

use super::*;
use camerata_ui_core::scan::inspection_run::ChecksToRun;
use std::collections::HashMap;

/// The choices of the run block. A new inspection screen starts with the default ones.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::cockpit) struct RunChoices {
    pub checks: ChecksToRun,
    /// The run mode picked, or `None` for the recommended one.
    pub mode: Option<String>,
    pub full: bool,
    /// The spend limit as it was typed.
    pub spend_limit: String,
    pub deep: bool,
}

impl Default for RunChoices {
    fn default() -> Self {
        Self {
            checks: ChecksToRun::All,
            mode: None,
            full: false,
            spend_limit: camerata_ui_core::scan::DEFAULT_SPEND_LIMIT_TEXT.to_string(),
            deep: false,
        }
    }
}

/// The choices of every project of this window, by project id.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct KeptRunChoices(Signal<HashMap<String, RunChoices>>);

impl Default for KeptRunChoices {
    fn default() -> Self {
        Self(Signal::new(HashMap::new()))
    }
}

/// The choices one inspection screen shows and changes.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::cockpit) struct RunChoicesHere {
    now: Signal<RunChoices>,
    kept: Option<KeptRunChoices>,
    /// The project the choices are of; blank until it is known.
    project: Signal<String>,
}

/// The run choices of `project`. They are read back once the project is known, unless something was
/// chosen here before that; what was chosen then is kept for it.
pub(in crate::cockpit) fn use_run_choices(project: &str) -> RunChoicesHere {
    let kept = try_use_context::<KeptRunChoices>();
    let first = project.to_string();
    let mut here = RunChoicesHere {
        now: use_signal(|| {
            kept.and_then(|k| k.0.peek().get(&first).cloned())
                .unwrap_or_default()
        }),
        kept,
        project: use_signal(|| first.clone()),
    };
    use_effect(use_reactive(&project.to_string(), move |project| {
        let before = here.project.peek().clone();
        if before == project {
            return;
        }
        here.project.set(project.clone());
        let chosen_before_it_was_known =
            before.is_empty() && *here.now.peek() != RunChoices::default();
        if chosen_before_it_was_known {
            here.keep();
            return;
        }
        let of_project = kept.and_then(|k| k.0.peek().get(&project).cloned());
        here.now.set(of_project.unwrap_or_default());
    }));
    here
}

impl RunChoicesHere {
    pub(in crate::cockpit) fn get(&self) -> RunChoices {
        self.now.read().clone()
    }

    /// Change the choices, here and in what is kept for the project.
    pub(in crate::cockpit) fn change(&mut self, change: impl FnOnce(&mut RunChoices)) {
        change(&mut self.now.write());
        self.keep();
    }

    fn keep(&self) {
        let project = self.project.peek().clone();
        if let (Some(KeptRunChoices(mut all)), false) = (self.kept, project.is_empty()) {
            let now = self.now.peek().clone();
            all.write().insert(project, now);
        }
    }
}
