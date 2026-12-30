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

/// Which choices were made on this screen.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Made {
    checks: bool,
    mode: bool,
    full: bool,
    spend_limit: bool,
    deep: bool,
}

impl Made {
    /// These and the ones that differ between `before` and `after`.
    fn and_between(self, before: &RunChoices, after: &RunChoices) -> Self {
        Self {
            checks: self.checks || before.checks != after.checks,
            mode: self.mode || before.mode != after.mode,
            full: self.full || before.full != after.full,
            spend_limit: self.spend_limit || before.spend_limit != after.spend_limit,
            deep: self.deep || before.deep != after.deep,
        }
    }

    /// `kept` with the choices that were made as they are in `now`.
    fn over(self, kept: &mut RunChoices, now: RunChoices) {
        if self.checks {
            kept.checks = now.checks;
        }
        if self.mode {
            kept.mode = now.mode;
        }
        if self.full {
            kept.full = now.full;
        }
        if self.spend_limit {
            kept.spend_limit = now.spend_limit;
        }
        if self.deep {
            kept.deep = now.deep;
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
    /// What was chosen while the project was not known.
    made: Signal<Made>,
}

/// The run choices of `project`. They are read back once the project is known. What was chosen here
/// before that stays as it was chosen, and every other choice is the one kept for the project.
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
        made: use_signal(Made::default),
    };
    use_effect(use_reactive(&project.to_string(), move |project| {
        let before = here.project.peek().clone();
        if before == project {
            return;
        }
        here.project.set(project.clone());
        let of_project = kept.and_then(|k| k.0.peek().get(&project).cloned());
        let mut choices = of_project.unwrap_or_default();
        let made = here.made.replace(Made::default());
        if made == Made::default() {
            here.now.set(choices);
            return;
        }
        made.over(&mut choices, here.now.peek().clone());
        here.now.set(choices);
        here.keep();
    }));
    here
}

impl RunChoicesHere {
    pub(in crate::cockpit) fn get(&self) -> RunChoices {
        self.now.read().clone()
    }

    /// Change the choices, here and in what is kept for the project.
    pub(in crate::cockpit) fn change(&mut self, change: impl FnOnce(&mut RunChoices)) {
        let before = self.now.peek().clone();
        change(&mut self.now.write());
        if self.project.peek().is_empty() {
            let made = self.made.peek().and_between(&before, &self.now.peek());
            self.made.set(made);
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The screen of a project that is known only after the first press.
    fn screen() -> Element {
        let kept = use_context_provider(KeptRunChoices::default);
        use_hook(|| {
            let mut all = kept.0;
            let of_project = RunChoices {
                checks: ChecksToRun::DeterministicOnly,
                spend_limit: "20".to_string(),
                ..RunChoices::default()
            };
            all.write().insert("p1".to_string(), of_project);
        });
        let mut project = use_signal(String::new);
        let mut here = use_run_choices(&project());
        let (choose, know) = ("choose".to_string(), "know".to_string());
        let shown = here.get();
        rsx! {
            button { "data-control": "{choose}", onclick: move |_| here.change(|c| c.full = true) }
            button { "data-control": "{know}", onclick: move |_| project.set("p1".to_string()) }
            p { "Shown: {shown:?}" }
            p { "Kept: {kept.0.read()[\"p1\"]:?}" }
        }
    }

    /// What was ticked before the project was known is added to what is kept for it. It used to
    /// replace all of it: a limit that was typed in was gone without a word.
    #[tokio::test(flavor = "current_thread")]
    async fn a_choice_made_before_the_project_is_known_keeps_the_others() {
        let both = RunChoices {
            checks: ChecksToRun::DeterministicOnly,
            spend_limit: "20".to_string(),
            full: true,
            ..RunChoices::default()
        };
        let both = format!("{both:?}").replace('"', "&#34;");
        let mut page = crate::delivery_notice::click_support::Mounted::mount(screen);
        page.click("choose");
        page.pump(50).await;
        page.click("know");
        page.pump(100).await;
        let html = page.html();
        assert!(html.contains(&format!("Shown: {both}")), "{html}\n{both}");
        assert!(html.contains(&format!("Kept: {both}")), "{html}\n{both}");
    }

    /// Every choice that was made on the screen counts, and no other: one that is forgotten here
    /// is a run with other checks or another limit than the reviewer sees.
    #[test]
    fn each_choice_that_was_made_is_kept_and_only_that_one() {
        let kept = RunChoices {
            spend_limit: "20".to_string(),
            ..RunChoices::default()
        };
        let changes: [fn(&mut RunChoices); 5] = [
            |c| c.checks = ChecksToRun::DeterministicOnly,
            |c| c.mode = Some("hygiene".to_string()),
            |c| c.full = !c.full,
            |c| c.spend_limit = "7".to_string(),
            |c| c.deep = !c.deep,
        ];
        for (n, change) in changes.iter().enumerate() {
            let before = RunChoices::default();
            let mut now = before.clone();
            change(&mut now);
            let mut expected = kept.clone();
            change(&mut expected);
            assert_ne!(expected, kept, "choice {n} changes something");
            let mut after = kept.clone();
            Made::default()
                .and_between(&before, &now)
                .over(&mut after, now);
            assert_eq!(after, expected, "choice {n}");
        }
    }
}
