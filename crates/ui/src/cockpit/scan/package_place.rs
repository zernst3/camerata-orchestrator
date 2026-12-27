//! Where a client's package is saved (tester, 26 December, point 27).
//!
//! The save dialog opened in the folder the operator had been in last, which was the inspected
//! repository: one press of Return put the client's package among the client's code, to be
//! committed with it. So the dialog opens in the folder the last package was saved in, or in
//! Documents, and a place inside a repository of the project is asked about before anything is
//! written.

use std::path::{Path, PathBuf};

use camerata_ui::platform::{self, SavedAt};
use camerata_ui_core::export_panel as text;
use dioxus::prelude::*;

use super::exports::ExportedPackage;
use super::running_export::ExportState;
use crate::toast::{push_toast, Toast, ToastKind};

/// Where the browser of the app keeps the folder.
const LAST_FOLDER: &str = "camerata.export.last-folder";

/// The folders of the project's repositories on this machine, by name. `None` when they could not
/// be read.
type Repositories = Option<Vec<(String, PathBuf)>>;

async fn repositories(project_id: &str) -> Repositories {
    let readiness = crate::readiness_gate::fetch_readiness(project_id).await?;
    let mut found = Vec::new();
    for repo in readiness.repos {
        for folder in [Some(repo.path), repo.root].into_iter().flatten() {
            if !folder.trim().is_empty() {
                found.push((repo.repo.clone(), PathBuf::from(folder)));
            }
        }
    }
    Some(found)
}

/// The repository that `folder` is in: one of the project's, by its name, or any other git
/// repository, by its folder. The question costs a press, a package among a client's code more.
fn repository_of(folder: &Path, repositories: &Repositories) -> Option<String> {
    // Links and `..` are followed first, so that another spelling of a place is still that place.
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let folder = real(folder);
    let known = repositories.iter().flatten();
    let mut of_the_project = known.filter(|(_, at)| folder.starts_with(real(at)));
    of_the_project
        .next()
        .map(|(name, _)| name.clone())
        .or_else(|| {
            let mut above = folder.ancestors();
            let at = above.find(|at| at.join(".git").exists())?;
            Some(at.display().to_string())
        })
}

/// The folder the dialog opens in: the last one a package was saved in, else Documents. Never one
/// that is gone or in a repository.
fn suggested(
    last: Option<PathBuf>,
    documents: Option<PathBuf>,
    repositories: &Repositories,
) -> Option<PathBuf> {
    [last, documents]
        .into_iter()
        .flatten()
        .find(|at| at.is_dir() && repository_of(at, repositories).is_none())
}

/// A package whose place is in a repository, not written yet.
pub(in crate::cockpit) struct Waiting {
    project_id: String,
    package: ExportedPackage,
    path: PathBuf,
    repository: String,
}

/// Saving a package, with the question about a place in a repository.
#[derive(Clone, Copy)]
pub(super) struct PackageSave {
    last_folder: Signal<Option<PathBuf>>,
    waiting: Signal<Option<Waiting>>,
    words_left: Signal<Option<camerata_api_types::review_view::WordsLeft>>,
    toasts: Signal<Vec<Toast>>,
}

/// Read the folder from the browser of the app, unless a package was saved since the app opened.
pub(super) fn use_last_folder(mut last_folder: Signal<Option<PathBuf>>) {
    use_effect(move || {
        spawn(async move {
            let mut read = document::eval(&format!(
                "var v = null; try {{ v = localStorage.getItem('{LAST_FOLDER}'); }} catch (e) {{}} \
                 dioxus.send(v);"
            ));
            if let Ok(Some(folder)) = read.recv::<Option<String>>().await {
                if last_folder.peek().is_none() {
                    last_folder.set(Some(PathBuf::from(folder)));
                }
            }
        });
    });
}

impl PackageSave {
    /// Saving the package of the export that `state` is about. Its signals are the app's, as the
    /// export is: the answer of the dialog can come after the panel has gone.
    pub(super) fn new(
        last_folder: Signal<Option<PathBuf>>,
        state: ExportState,
        toasts: Signal<Vec<Toast>>,
    ) -> Self {
        Self {
            last_folder,
            waiting: state.waiting,
            words_left: state.words_left,
            toasts,
        }
    }

    /// A new export starts: the question about the one before is answered by it.
    pub(super) fn forget(mut self) {
        self.waiting.set(None);
    }

    /// Ask for a place and write there, unless it is in a repository.
    pub(super) async fn ask(self, project_id: String, package: ExportedPackage) {
        self.ask_again(project_id, package, None).await;
    }

    /// [`Self::ask`], after the place `before` was not wanted. Cancel goes back to the question
    /// about it: the package is finished and would have to be made again.
    async fn ask_again(
        mut self,
        project_id: String,
        package: ExportedPackage,
        before: Option<(PathBuf, String)>,
    ) {
        let repositories = repositories(&project_id).await;
        let folder = suggested(
            self.last_folder.peek().clone(),
            camerata_api_types::data_dir::documents_dir(),
            &repositories,
        );
        let hold = |path: &Path| {
            path.parent()
                .is_some_and(|at| repository_of(at, &repositories).is_some())
        };
        let answer = platform::current()
            .save_file_in(folder.as_deref(), &package.filename, &package.bytes, &hold)
            .await;
        match answer {
            SavedAt::Saved(path) => {
                if let Some(at) = path.parent() {
                    self.remember(at);
                }
                self.saved(package);
            }
            SavedAt::Held(path) => {
                let repository = path
                    .parent()
                    .and_then(|at| repository_of(at, &repositories))
                    .unwrap_or_default();
                self.waiting.set(Some(Waiting {
                    project_id,
                    package,
                    path,
                    repository,
                }));
            }
            SavedAt::Cancelled => {
                if let Some((path, repository)) = before {
                    self.waiting.set(Some(Waiting {
                        project_id,
                        package,
                        path,
                        repository,
                    }));
                }
            }
            SavedAt::Failed => push_toast(self.toasts, ToastKind::Error, text::NOT_WRITTEN),
        }
    }

    /// The operator wants it there. The folder is not remembered for the next time.
    fn write_here(mut self) {
        let Some(waiting) = self.waiting.take() else {
            return;
        };
        match std::fs::write(&waiting.path, &waiting.package.bytes) {
            Ok(()) => self.saved(waiting.package),
            Err(_) => push_toast(self.toasts, ToastKind::Error, text::NOT_WRITTEN),
        }
    }

    fn choose_another(mut self) {
        if let Some(w) = self.waiting.take() {
            // The package would be gone with the panel, were this one of its tasks.
            dioxus::core::spawn_forever(self.ask_again(
                w.project_id,
                w.package,
                Some((w.path, w.repository)),
            ));
        }
    }

    fn saved(mut self, package: ExportedPackage) {
        push_toast(self.toasts, ToastKind::Info, "Product export saved.");
        self.words_left.set(package.words_left);
    }

    fn remember(&mut self, folder: &Path) {
        self.last_folder.set(Some(folder.to_path_buf()));
        let value = serde_json::to_string(&folder.to_string_lossy()).unwrap_or_default();
        document::eval(&format!(
            "try {{ localStorage.setItem('{LAST_FOLDER}', {value}); }} catch (e) {{}}"
        ));
    }
}

/// The `data-control` mark of the answer that keeps the chosen folder, for a test to press it.
pub(super) const SAVE_HERE: &str = "package-save-here";

/// The question, while a package waits for its answer.
#[component]
pub(super) fn PackageInRepository(save: PackageSave) -> Element {
    let waiting = save.waiting;
    let Some((folder, repository)) = waiting.read().as_ref().map(|w| {
        let at = w.path.parent().unwrap_or(&w.path);
        (at.display().to_string(), w.repository.clone())
    }) else {
        return rsx! {};
    };
    let (head, why) = text::in_a_repository(&folder, &repository);
    rsx! {
        div { class: "export-words", role: "alert", "data-control": "package-in-repository",
            p { class: "export-words-head", "{head}" }
            p { class: "export-words-text", "{why}" }
            div { class: "queue-prompt-actions",
                button { class: "btn-run", "data-control": "package-other-folder",
                    onclick: move |_| save.choose_another(),
                    "Choose another folder"
                }
                button { class: "btn-edit-sm", "data-control": SAVE_HERE,
                    onclick: move |_| save.write_here(),
                    "Save it here"
                }
            }
        }
    }
}

impl PartialEq for PackageSave {
    fn eq(&self, other: &Self) -> bool {
        self.waiting == other.waiting
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let all = tempfile::tempdir().expect("a folder");
        let (code, ours) = (all.path().join("portal/docs"), all.path().join("packages"));
        for at in [&code, &ours] {
            std::fs::create_dir_all(at).expect("a folder");
        }
        (all, code, ours)
    }

    #[test]
    fn a_folder_anywhere_in_a_repository_of_the_project_is_found() {
        let (all, code, ours) = folders();
        let known = Some(vec![("acme/portal".to_string(), all.path().join("portal"))]);
        assert_eq!(repository_of(&code, &known).as_deref(), Some("acme/portal"));
        assert_eq!(repository_of(&ours, &known), None);
        // Another way to write the same place, and a neighbor whose name begins alike.
        let round = ours.join("../portal");
        assert_eq!(
            repository_of(&round, &known).as_deref(),
            Some("acme/portal")
        );
        let neighbor = all.path().join("portal-packages");
        std::fs::create_dir_all(&neighbor).expect("a folder");
        assert_eq!(repository_of(&neighbor, &known), None);
    }

    #[test]
    fn a_git_folder_counts_also_when_it_is_not_one_of_the_project() {
        let (all, code, ours) = folders();
        assert_eq!(repository_of(&code, &None), None);
        // Another client's, or one without a linked folder.
        let known = Some(vec![("acme/other".to_string(), all.path().join("other"))]);
        std::fs::create_dir_all(all.path().join("portal/.git")).expect("a folder");
        for repositories in [&None, &known] {
            assert!(repository_of(&code, repositories).is_some_and(|at| at.ends_with("portal")));
        }
        assert_eq!(repository_of(&ours, &None), None);
    }

    #[test]
    fn the_dialog_opens_in_the_last_folder_else_in_documents_and_never_in_a_repository() {
        let (all, code, ours) = folders();
        let known = Some(vec![("acme/portal".to_string(), all.path().join("portal"))]);
        let documents = Some(all.path().to_path_buf());
        let at = |last: Option<PathBuf>| suggested(last, documents.clone(), &known);
        assert_eq!(at(Some(ours.clone())), Some(ours));
        assert_eq!(at(None), documents);
        assert_eq!(at(Some(code)), documents, "a repository is no suggestion");
        assert_eq!(at(Some(all.path().join("gone"))), documents);
        assert_eq!(suggested(None, None, &known), None);
    }
}
