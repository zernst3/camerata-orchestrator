use super::*;

impl UowStore {
    /// In-memory only — no persistence (tests / no data dir).
    pub fn new() -> Self {
        Self::default()
    }

    /// Persist to (and rehydrate from) `path`.
    ///
    /// # Panics
    ///
    /// When the file exists but cannot be read or holds a record that does not parse
    /// ([`Self::try_at`] reports it). The server refuses to start rather than load an empty
    /// store: the next write would replace the file and silently delete every unit in it.
    pub fn at(path: PathBuf) -> Self {
        match Self::try_at(path) {
            Ok(store) => store,
            Err(e) => {
                crate::print::errln!("[camerata] refusing to start: {e}");
                panic!("refusing to start: {e}");
            }
        }
    }

    /// Like [`Self::at`], reporting a bad store file instead of panicking. A missing file is
    /// an empty store. A file that cannot be read, is not a JSON object, or holds a record
    /// that does not deserialize is an `Err` naming every bad record; the file is left
    /// untouched so it can be repaired by hand.
    ///
    /// The file holds either the current envelope (`version`, `next_native_number`, `units`)
    /// or the legacy shape (the unit map itself), which still loads.
    pub fn try_at(path: PathBuf) -> Result<Self, String> {
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
        };
        let mut mem: HashMap<String, UnitOfWork> = HashMap::new();
        let mut stored_next = 0u64;
        if !text.trim().is_empty() {
            let value: serde_json::Value = serde_json::from_str(&text)
                .map_err(|e| format!("{} is not valid JSON: {e}", path.display()))?;
            let serde_json::Value::Object(top) = value else {
                return Err(format!("{} is not a JSON object", path.display()));
            };
            let is_envelope = top.get("version").is_some()
                && top.get("units").is_some_and(serde_json::Value::is_object);
            let (records, next) = if is_envelope {
                let units = match top.get("units") {
                    Some(serde_json::Value::Object(units)) => units.clone(),
                    _ => serde_json::Map::new(),
                };
                let next = top
                    .get("next_native_number")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0);
                (units, next)
            } else {
                (top, 0)
            };
            stored_next = next;
            let mut bad: Vec<String> = Vec::new();
            for (key, record) in records {
                match serde_json::from_value::<UnitOfWork>(record) {
                    Ok(uow) => {
                        mem.insert(key, uow);
                    }
                    Err(e) => bad.push(format!("`{key}`: {e}")),
                }
            }
            if !bad.is_empty() {
                bad.sort();
                return Err(format!(
                    "{} holds {} record(s) that do not parse ({}). The file was not changed; \
                     repair or remove those records and start again.",
                    path.display(),
                    bad.len(),
                    bad.join("; ")
                ));
            }
        }
        // Records written before units carried their own repository and tracker link get
        // them from their GitHub issue key (in memory; persisted on the next write).
        for uow in mem.values_mut() {
            uow.adopt_legacy_github_key();
        }
        let highest = mem
            .values()
            .filter_map(|u| u.native_number)
            .max()
            .unwrap_or(0);
        let next_native = stored_next.max(highest + 1).max(1);
        Ok(Self {
            path: Some(Arc::new(path)),
            mem: Arc::new(Mutex::new(mem)),
            next_native: Arc::new(Mutex::new(next_native)),
            artifacts: None,
            runtime: None,
            post_story_hook: None,
            workspace_root: None,
        })
    }

    /// Attach a central [`ArtifactStore`] so decision records and investigation
    /// notes are persisted with full revision history (ROUTE-A). Returns a new
    /// handle sharing the same in-memory map + file path as `self`.
    ///
    /// The current tokio runtime handle is captured here so the sync mutator API
    /// can drive the store's async methods. Call this from inside the tokio
    /// runtime (it is, during `AppState` construction). If no runtime is current,
    /// the store is still attached but writes degrade gracefully to in-memory/JSON
    /// only (the handle capture is best-effort).
    pub fn with_artifacts(mut self, artifacts: Arc<dyn ArtifactStore>) -> Self {
        self.runtime = tokio::runtime::Handle::try_current().ok();
        self.artifacts = Some(artifacts);
        self
    }

    /// Attach a [`PostStoryHook`] to be called at the END of [`Self::sign_off`]
    /// (PROC-STORY-DOCS-1). The hook is invoked with a [`StoryCompletion`] snapshot
    /// that includes the story id, decisions, run summary, and workspace root.
    ///
    /// Hook failures are non-fatal: the sign-off is already persisted by the time the
    /// hook fires. A doc-write error is logged (to stderr in the current process) and
    /// the sign-off result is returned unchanged.
    ///
    /// Builder form: returns a new handle sharing the same in-memory map + file path
    /// as `self`.
    pub fn with_story_doc_hook(mut self, hook: Arc<dyn PostStoryHook>) -> Self {
        self.post_story_hook = Some(hook);
        self
    }

    /// Attach the post-story documentation hook **gated on the project's ruleset**
    /// (PROC-STORY-DOCS-1), mirroring how the test-tamper guard consults
    /// [`crate::test_tamper::test_tamper_escalation`] before it acts.
    ///
    /// The hook is attached only when `PROC-STORY-DOCS-1` is SELECTED in the
    /// project's rule selections, and the emitter is built with the chosen
    /// option's [`camerata_agent::post_story_hook::DocConvention`]. When the rule
    /// is NOT selected, NO hook is attached, so [`Self::sign_off`] never emits docs
    /// for a project that did not opt in. (When selected with a non-`per-story-docs`
    /// option, the hook IS attached but the emitter no-ops for that convention.)
    ///
    /// This closes the same class of gap the test-tamper guard fixed: a mechanism
    /// that fired structurally (whenever a hook was attached) rather than on the
    /// project's selection + chosen option.
    ///
    /// Builder form: returns a new handle sharing the same in-memory map + file path.
    pub fn with_story_doc_hook_for_selections(
        self,
        selections: &[crate::project::RuleSelection],
    ) -> Self {
        match crate::story_docs_gate::story_docs_convention(selections) {
            // Selected: attach an emitter built with the chosen convention. The
            // emitter itself honours the option (no-op for non-per-story-docs).
            Some(convention) => {
                self.with_story_doc_hook(Arc::new(StoryDocEmitter::new(convention)))
            }
            // Not selected: leave the hook unset so sign_off never emits docs.
            None => self,
        }
    }

    /// Set the workspace root passed to the post-story hook in [`Self::sign_off`].
    ///
    /// The workspace root is the ABSOLUTE path to the root of the repo being
    /// governed. Documentation is written under `<workspace_root>/docs/<story_id>/`.
    ///
    /// Builder form: returns a new handle sharing the same in-memory map + file path.
    pub fn with_workspace_root(mut self, root: PathBuf) -> Self {
        self.workspace_root = Some(root);
        self
    }

    // ── private helpers ───────────────────────────────────────────────────────

    pub(super) fn now_rfc3339() -> String {
        chrono::Utc::now().to_rfc3339()
    }

    /// A process-unique token for a draft UoW id (`draft-<token>`). Combines the
    /// nanosecond wall clock with a monotonic process-local counter so two blanks
    /// created in the same nanosecond still get distinct ids (no `uuid` dependency).
    pub(super) fn next_draft_token() -> String {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        format!("{nanos:x}-{n:x}")
    }

    /// Run an async artifact-store operation to completion from the sync UoW API.
    ///
    /// Uses the captured runtime handle. When called from within a tokio worker
    /// thread (the normal case, inside an Axum handler), wraps the blocking wait in
    /// [`tokio::task::block_in_place`] so the worker thread is allowed to block
    /// without stalling the scheduler. Returns `None` when no runtime/store is
    /// attached.
    ///
    /// # Runtime flavour requirement (BUG-UOW-1 / BUG-INT-1)
    ///
    /// `block_in_place` is only valid on a `rt-multi-thread` Tokio runtime. The
    /// server entry point uses `#[tokio::main]` with the multi-thread flavour, so
    /// this is always satisfied in production. Calling this from a `current-thread`
    /// runtime (e.g. the default `#[tokio::test]` harness) previously caused a panic
    /// that was silently swallowed by `catch_unwind`, silently discarding artifact
    /// writes. The fix makes the invariant explicit:
    ///
    /// - On a `MultiThread` runtime: use `block_in_place` as before (correct).
    /// - On a `CurrentThread` runtime: emit a `tracing::warn!` and return `None` so
    ///   the failure is observable rather than silent. This gracefully degrades to the
    ///   inline-only path in any test that uses the default single-thread harness.
    ///
    /// The `catch_unwind` / `AssertUnwindSafe` approach is removed: it asserted
    /// unwind-safety without evidence, masked all panics from `block_in_place`
    /// (including unexpected internal state corruption), and produced an indistinct
    /// `None` that callers could not distinguish from "no runtime attached".
    pub(super) fn block_on_artifacts<F, T>(&self, fut: F) -> Option<T>
    where
        F: std::future::Future<Output = T>,
    {
        let handle = self.runtime.as_ref()?;
        // Assert the multi-thread runtime invariant explicitly (BUG-UOW-1 / BUG-INT-1).
        match handle.runtime_flavor() {
            tokio::runtime::RuntimeFlavor::MultiThread => {
                // Safe to block the current worker thread.
                Some(tokio::task::block_in_place(|| handle.block_on(fut)))
            }
            other => {
                // CurrentThread (or any other future flavour): block_in_place would
                // panic. Degrade gracefully so the inline/JSON path still works.
                crate::print::errln!(
                    "[camerata] block_on_artifacts: block_in_place requires rt-multi-thread \
                     (current flavor: {other:?}); artifact store write skipped. \
                     Use #[tokio::test(flavor = \"multi_thread\")] in tests that exercise \
                     the artifact store path."
                );
                None
            }
        }
    }

    /// Persist a story's full decision set into the artifact store as one new
    /// revision, if a store is attached. Best-effort: a store failure never breaks
    /// the in-memory/JSON write that already happened. `op` is `Create` for the
    /// first revision of this story's decisions and `Update` thereafter; `actor`
    /// reflects who drove the change.
    pub(super) fn persist_decisions(&self, story_id: &str, decisions: &[DecisionRecord]) {
        let Some(artifacts) = self.artifacts.clone() else {
            return;
        };
        let aid = decisions_artifact_id(story_id);
        let payload = match encode(&decisions.to_vec()) {
            Ok(p) => p,
            Err(_) => return,
        };
        // Decide Create vs Update by whether a prior revision exists. The actor is
        // derived from the freshest decision provenance: a set with any user-touched
        // decision is attributed to the user, else the AI.
        let actor = if decisions.iter().any(|d| {
            matches!(
                d.outcome,
                DecisionOutcome::Approved | DecisionOutcome::Rejected { .. }
            )
        }) {
            EditActor::User
        } else {
            EditActor::Ai
        };
        let now = chrono::Utc::now();
        let _ = self.block_on_artifacts(async move {
            let existing = artifacts
                .current_artifact(UOW_ARTIFACT_PROJECT, ArtifactKind::DecisionRecord, &aid)
                .await
                .ok()
                .flatten();
            let op = if existing.is_some() {
                RevisionOp::Update
            } else {
                RevisionOp::Create
            };
            artifacts
                .record_revision(&NewRevision::new(
                    UOW_ARTIFACT_PROJECT,
                    ArtifactKind::DecisionRecord,
                    &aid,
                    actor,
                    op,
                    payload,
                    now,
                ))
                .await
        });
    }

    /// Read a story's decision set from the artifact store's latest revision, if a
    /// store is attached and a revision exists. Returns `None` when there is no
    /// store, no revision, or the payload cannot be decoded — the caller then falls
    /// back to the inline `decisions` cache (back-compat).
    pub(super) fn load_decisions_from_store(&self, story_id: &str) -> Option<Vec<DecisionRecord>> {
        let artifacts = self.artifacts.clone()?;
        let aid = decisions_artifact_id(story_id);
        let rev = self.block_on_artifacts(async move {
            artifacts
                .current_artifact(UOW_ARTIFACT_PROJECT, ArtifactKind::DecisionRecord, &aid)
                .await
                .ok()
                .flatten()
        })??;
        rev.decode::<Vec<DecisionRecord>>().ok()
    }

    /// One-time hydrate: if this story has inline decisions (loaded from an older
    /// `uow.json`) but NO revision yet in the store, migrate them into the store as
    /// the first revision so no data is lost when the store becomes the source of
    /// truth. Best-effort and idempotent (skips when a revision already exists).
    ///
    /// Returns the existing store contents when the hydrate is skipped (store already
    /// had history), or the newly-written `inline` slice (as `Some(inline.to_vec())`)
    /// when the hydrate ran. Returns `None` when no artifacts store is attached or the
    /// inline set is empty.
    ///
    /// The caller (`decisions_for`) uses this return value to avoid a second
    /// `load_decisions_from_store` round-trip on the same call (BUG-UOW-4).
    pub(super) fn hydrate_inline_decisions_into_store(
        &self,
        story_id: &str,
        inline: &[DecisionRecord],
    ) -> Option<Vec<DecisionRecord>> {
        if self.artifacts.is_none() || inline.is_empty() {
            return None;
        }
        // Check whether the store already has a revision.
        if let Some(existing) = self.load_decisions_from_store(story_id) {
            return Some(existing); // store already has history; nothing to migrate.
        }
        // No revision yet — seed the store from the inline cache.
        self.persist_decisions(story_id, inline);
        // Return the inline set; it is now the store's first revision.
        Some(inline.to_vec())
    }

    /// Best-effort flush to disk. The in-memory state is always authoritative.
    pub(super) fn flush(&self) {
        let Some(p) = &self.path else { return };
        let Ok(map) = self.mem.lock() else { return };
        let Ok(next) = self.next_native.lock() else {
            return;
        };
        let file = StoreFileRef {
            version: 2,
            next_native_number: *next,
            units: &map,
        };
        if let Ok(s) = serde_json::to_string(&file) {
            let _ = std::fs::write(p.as_ref(), s);
        }
    }

    // ── public API ────────────────────────────────────────────────────────────

    /// Delete a UoW entirely. Returns `true` if one was removed. Persists the removal.
    /// The UI gates this behind an "are you sure?" confirmation.
    pub fn delete(&self, story_id: &str) -> bool {
        let removed = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            map.remove(story_id).is_some()
        };
        if removed {
            self.flush();
        }
        removed
    }

    /// Delete several UoWs at once and persist once. When the write fails nothing is removed
    /// (memory and file agree) and the error is returned. Returns how many were removed.
    pub fn remove_many(&self, story_ids: &[String]) -> std::io::Result<usize> {
        let mut map = self.mem.lock().expect("uow mutex poisoned");
        let kept: HashMap<String, UnitOfWork> = map
            .iter()
            .filter(|(id, _)| !story_ids.iter().any(|s| s == *id))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let removed = map.len() - kept.len();
        if removed == 0 {
            return Ok(0);
        }
        if let Some(p) = &self.path {
            let next = self
                .next_native
                .lock()
                .map_err(|_| std::io::Error::other("uow counter poisoned"))?;
            let file = StoreFileRef {
                version: 2,
                next_native_number: *next,
                units: &kept,
            };
            let json = serde_json::to_string(&file).map_err(std::io::Error::other)?;
            std::fs::write(p.as_ref(), json)?;
        }
        *map = kept;
        Ok(removed)
    }

    /// Return the UoW for `story_id`, creating a default one if it does not exist yet.
    ///
    /// When this materializes a NEW UoW it persists immediately. Without this, a UoW
    /// created via `/api/uow/from-workitem` (which only calls `get_or_create`, with no
    /// follow-up mutating call) never reached `uow.json` and vanished between sessions —
    /// the architect would create UoWs and find them gone on reopening Camerata.
    pub fn get_or_create(&self, story_id: &str) -> UnitOfWork {
        // Materialize under the lock, then release it BEFORE flushing (flush re-locks the
        // same mutex — flushing while holding the guard would deadlock).
        let (uow, created) = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let created = !map.contains_key(story_id);
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    updated: Self::now_rfc3339(),
                    ..UnitOfWork::keyed(story_id)
                })
                .clone();
            (uow, created)
        };
        if created {
            self.flush();
        }
        uow
    }

    /// ROUTES-8: return the UoW for `story_id` WITHOUT creating one, or `None` if absent.
    ///
    /// READ handlers (`GET /api/uow/:id`, attachments, diagram, and the mockup parent lookup)
    /// must use this, not `get_or_create`: a GET with a typo'd / non-existent id used to
    /// materialize AND PERSIST a junk empty UoW that then showed up in every list view. A read
    /// has no business writing. `get_or_create` remains for WRITE paths that legitimately
    /// upsert (author, attach, diagram-set, publish, run start).
    pub fn get(&self, story_id: &str) -> Option<UnitOfWork> {
        let map = self.mem.lock().expect("uow mutex poisoned");
        map.get(story_id).cloned()
    }

    /// ROUTES-8: return the stored UoW for `story_id`, or a TRANSIENT default (with the
    /// `story_id` set) that is NOT persisted. For read handlers that must always return a
    /// UoW-shaped body (e.g. `GET /api/uow/:id`) but must not write a junk record for an
    /// unknown id. The prior `get_or_create` behaviour persisted the default; this does not.
    pub fn get_or_default(&self, story_id: &str) -> UnitOfWork {
        self.get(story_id)
            .unwrap_or_else(|| UnitOfWork::keyed(story_id))
    }

    /// The repository of the unit `story_id` ([`UnitOfWork::repo`]). Reads without creating:
    /// an unknown id resolves like a fresh unit for that key would. `None` when the unit names
    /// no repository.
    pub fn repo_for(&self, story_id: &str) -> Option<String> {
        self.get_or_default(story_id).repo().map(str::to_string)
    }

    /// The numeric story-id reference for Camerata's commit and PR messages on the unit
    /// `story_id` ([`UnitOfWork::commit_reference`]). Reads without creating.
    pub fn commit_reference_for(&self, story_id: &str) -> String {
        self.get_or_default(story_id).commit_reference()
    }

    /// Create a NATIVE unit of work: tracked by Camerata itself, with no board and no tracker
    /// item. The key is `uow-<token>`; the unit gets the next native number (a counter that
    /// only goes up and is saved with the store, so a deleted unit's number is never handed
    /// out again), the repository it works in (`None` to pick it at Intake), and the creating
    /// project. Persists immediately and returns the unit.
    ///
    /// # Errors
    ///
    /// When `repo` is given but is not an `OWNER/REPO` coordinate
    /// ([`camerata_api_types::uow::validate_repo_name`]); nothing is created.
    pub fn create_native(
        &self,
        repo: Option<String>,
        project_id: Option<String>,
    ) -> Result<UnitOfWork, String> {
        let repo = repo.map(|r| r.trim().to_string()).filter(|r| !r.is_empty());
        if let Some(repo) = repo.as_deref() {
            camerata_api_types::uow::validate_repo_name(repo)?;
        }
        let id = format!("uow-{}", Self::next_draft_token());
        let now = Self::now_rfc3339();
        let uow = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let mut next = self.next_native.lock().expect("uow counter poisoned");
            let highest = map
                .values()
                .filter_map(|u| u.native_number)
                .max()
                .unwrap_or(0);
            let number = (*next).max(highest + 1).max(1);
            *next = number + 1;
            let uow = UnitOfWork {
                story_id: id.clone(),
                repo,
                native_number: Some(number),
                project_id,
                updated: now,
                ..Default::default()
            };
            map.insert(id, uow.clone());
            uow
        };
        self.flush();
        Ok(uow)
    }

    /// Create a blank DRAFT UoW with an empty authoring state and no work item.
    ///
    /// The key is a draft id (`draft-<uuid>`); the UoW carries `authoring =
    /// Some(default)` and `work_item` stays unset (resolved as `None` by `/api/uows`).
    /// The draft id is the UoW key for its whole lifecycle: after publish the work-item
    /// reference is carried on the spine story, so the key is never re-mapped (see the
    /// build decision doc). Persists immediately. Returns the created UoW.
    pub fn create_blank(&self) -> UnitOfWork {
        self.create_blank_with_parent(None, None)
    }

    /// Create a blank DRAFT UoW with an optional `parent_id` and an optional
    /// `project_id`. When `parent_id` is `Some`, the normalized number string is stored on
    /// the UoW and carried through to the publish step, where a native GitHub sub-issue link
    /// is created. When `project_id` is `Some`, the draft is scoped to that project so it
    /// appears in that project's `list_for_project` view (and only that project's) even
    /// though it has no resolvable repo yet. Otherwise identical to [`Self::create_blank`].
    pub fn create_blank_with_parent(
        &self,
        parent_id: Option<String>,
        project_id: Option<String>,
    ) -> UnitOfWork {
        let id = format!("draft-{}", Self::next_draft_token());
        let now = Self::now_rfc3339();
        let uow = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = UnitOfWork {
                story_id: id.clone(),
                authoring: Some(AuthoringState::default()),
                parent_id,
                project_id,
                updated: now,
                ..Default::default()
            };
            map.insert(id, uow.clone());
            uow
        };
        self.flush();
        uow
    }

    /// Set (or clear) the `parent_id` on an existing DRAFT UoW. The architect picks the
    /// parent issue from the authoring screen itself (rather than up front in the nav), so
    /// this updates the stored value the publish step later consumes to create a native
    /// GitHub sub-issue link. `parent_id = None` clears any previously-set parent. Returns
    /// the updated UoW (a no-op clone when the story id is unknown). Persists.
    pub fn set_draft_parent(&self, story_id: &str, parent_id: Option<String>) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    authoring: Some(AuthoringState::default()),
                    ..UnitOfWork::keyed(story_id)
                });
            uow.parent_id = parent_id;
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Append a chat turn to a draft UoW's authoring state and overwrite the current
    /// draft title/body. The first user message is also recorded as the
    /// `requirements_prompt` (when it is still empty). Materializes an authoring state
    /// if the UoW does not have one yet. Returns the updated UoW.
    ///
    /// `user_message` / `ai_reply` are appended in that order (user first, then ai).
    /// `draft_title` / `draft_body` replace the current draft. Persists.
    #[allow(clippy::too_many_arguments)]
    pub fn append_authoring_turn(
        &self,
        story_id: &str,
        user_message: &str,
        ai_reply: &str,
        draft_title: &str,
        draft_body: &str,
    ) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    authoring: Some(AuthoringState::default()),
                    ..UnitOfWork::keyed(story_id)
                });
            let st = uow.authoring.get_or_insert_with(AuthoringState::default);
            if st.requirements_prompt.trim().is_empty() {
                st.requirements_prompt = user_message.to_string();
            }
            st.chat.push(AuthorChatMessage {
                role: "user".to_string(),
                text: user_message.to_string(),
            });
            st.chat.push(AuthorChatMessage {
                role: "ai".to_string(),
                text: ai_reply.to_string(),
            });
            st.draft_title = draft_title.to_string();
            st.draft_body = draft_body.to_string();
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Link a (draft) UoW to a newly-created work item: set its `work_item` reference
    /// to the canonical story id. The UoW KEY is NOT changed (the draft id stays the
    /// key; the work-item ref carries the real `owner/repo#num`). Appends a history
    /// entry so the publish act is visible in the timeline. Returns the updated UoW.
    pub fn link_work_item(&self, story_id: &str, work_item_story_id: &str) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.work_item = Some(work_item_story_id.to_string());
            // The published issue becomes the draft's tracker link and repository.
            uow.adopt_legacy_github_key();
            uow.history.push(HistoryEntry {
                ts: now.clone(),
                kind: "authored".to_string(),
                text: format!(
                    "Story authored with AI and published to the board: {work_item_story_id}"
                ),
            });
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// All known UoWs, in arbitrary order.
    pub fn list(&self) -> Vec<UnitOfWork> {
        self.mem
            .lock()
            .expect("uow mutex poisoned")
            .values()
            .cloned()
            .collect()
    }

    /// UoWs whose repo is in `repos`, resolved purely by repo (NO project-id scoping).
    ///
    /// The repo is the unit's own ([`UnitOfWork::repo`]): a draft published to an issue took
    /// the issue's repository when it was linked, while its KEY stays the original `draft-…`
    /// id. This keeps a LINKED draft visible under its work item's project while still
    /// EXCLUDING an unlinked draft that names no repository.
    ///
    /// Use this for repo-only sweeps (e.g. the startup worktree teardown that unions every
    /// project's repos): a blank draft has no worktree and no resolvable repo, so it must
    /// NOT be included. For an active-project view that should also include that project's
    /// own blank drafts, use [`Self::list_for_project`].
    pub fn list_for_repos(&self, repos: &[String]) -> Vec<UnitOfWork> {
        self.mem
            .lock()
            .expect("uow mutex poisoned")
            .values()
            .filter(|u| u.repo().is_some_and(|r| repos.iter().any(|p| p == r)))
            .cloned()
            .collect()
    }

    /// UoWs visible to the project `project_id` whose repos are `repos`.
    ///
    /// A UoW is included when EITHER:
    /// - it was created by this project (`u.project_id == Some(project_id)`) — this is what
    ///   brings a brand-new blank draft (no `work_item`, `draft-<uuid>` key, no resolvable
    ///   repo) into its OWN project's view, OR
    /// - its repo (resolved `work_item` → else `story_id`) is in `repos` — the normal
    ///   repo-resident UoW path.
    ///
    /// Cross-project isolation is preserved: another project's draft has a DIFFERENT
    /// `project_id` and no in-`repos` repo, so it is excluded here.
    pub fn list_for_project(&self, project_id: &str, repos: &[String]) -> Vec<UnitOfWork> {
        self.mem
            .lock()
            .expect("uow mutex poisoned")
            .values()
            .filter(|u| {
                if u.project_id.as_deref() == Some(project_id) {
                    return true;
                }
                u.repo().is_some_and(|r| repos.iter().any(|p| p == r))
            })
            .cloned()
            .collect()
    }

    /// Return `true` when the story's UoW has an evidence record with a critical
    /// scoped-scan finding that blocks sign-off. Reads under the mutex so the result
    /// reflects the CURRENT (not a snapshot) state.
    ///
    /// # BUG-12 partial mitigation
    ///
    /// The `sign_off_run` handler in `lib.rs` calls `get_or_create` to snapshot the
    /// UoW, checks `snapshot.is_sign_off_blocked()`, and then calls `uow.sign_off`.
    /// Between the snapshot and the sign-off mutation a concurrent `attach_evidence`
    /// could change the block state. Using THIS method instead of snapshotting reduces
    /// the window to the gap between the method returning and the sign_off call, but
    /// does not fully eliminate the race (a full fix requires the block check inside
    /// the sign_off mutex, which requires touching lib.rs — out of this agent's confine).
    /// The single-server architecture makes the race extremely unlikely in practice.
    pub fn is_sign_off_blocked(&self, story_id: &str) -> bool {
        let map = self.mem.lock().expect("uow mutex poisoned");
        map.get(story_id)
            .map(|uow| uow.is_sign_off_blocked())
            .unwrap_or(false)
    }

    /// Set the dev status for a story's UoW, creating it if needed.
    pub fn set_status(&self, story_id: &str, status: DevStatus) {
        let mut map = self.mem.lock().expect("uow mutex poisoned");
        let uow = map
            .entry(story_id.to_string())
            .or_insert_with(|| UnitOfWork {
                ..UnitOfWork::keyed(story_id)
            });
        uow.dev_status = status;
        uow.updated = Self::now_rfc3339();
        drop(map);
        self.flush();
    }

    /// The findings of a story's unit that are still `Open`, oldest first. A read: it never
    /// creates a unit.
    pub fn open_review_findings(&self, story_id: &str) -> Vec<RecordedReviewFinding> {
        let map = self.mem.lock().expect("uow mutex poisoned");
        map.get(story_id)
            .map(|u| {
                u.review_findings
                    .iter()
                    .filter(|f| matches!(f.status, ReviewFindingStatus::Open))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Record one Layer-3 review of a story's unit (creating it if needed).
    ///
    /// `findings` are what the review reported. A finding with the same `(severity, title)` as
    /// one still `Open` is the same finding and stays `Open` (not added twice); every other
    /// finding is added `Open`. LOW findings of a passing review are recorded too: the architect
    /// decides them at sign-off.
    ///
    /// `confirmed_fixed` are the titles the reviewer verified gone (`[FIXED]` lines of a
    /// trustworthy reply). An `Open` finding becomes `Fixed { run_id, iteration }` ONLY when its
    /// title is confirmed and this review did not report it again. A finding the review merely
    /// failed to mention stays `Open`: silence is not evidence. Returns how many findings this
    /// review marked fixed.
    pub fn record_review_findings(
        &self,
        story_id: &str,
        run_id: &str,
        iteration: usize,
        findings: &[crate::review_agent::ReviewFinding],
        confirmed_fixed: &[String],
    ) -> usize {
        let severity_wire = |f: &crate::review_agent::ReviewFinding| match f.severity {
            crate::review_agent::ReviewSeverity::High => "high",
            crate::review_agent::ReviewSeverity::Medium => "medium",
            crate::review_agent::ReviewSeverity::Low => "low",
        };
        // Titles compare ignoring case and runs of whitespace.
        let norm = |s: &str| {
            s.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        };
        let confirmed: Vec<String> = confirmed_fixed.iter().map(|t| norm(t)).collect();
        let reported: Vec<String> = findings.iter().map(|f| norm(&f.title)).collect();
        let mut fixed = 0usize;
        {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork::keyed(story_id));
            for rec in uow.review_findings.iter_mut() {
                let title = norm(&rec.title);
                if matches!(rec.status, ReviewFindingStatus::Open)
                    && confirmed.contains(&title)
                    && !reported.contains(&title)
                {
                    rec.status = ReviewFindingStatus::Fixed {
                        run_id: run_id.to_string(),
                        iteration,
                    };
                    fixed += 1;
                }
            }
            for f in findings {
                let sev = severity_wire(f);
                let already_open = uow.review_findings.iter().any(|rec| {
                    matches!(rec.status, ReviewFindingStatus::Open)
                        && rec.severity == sev
                        && rec.title == f.title
                });
                if !already_open {
                    uow.review_findings.push(RecordedReviewFinding {
                        run_id: run_id.to_string(),
                        iteration,
                        severity: sev.to_string(),
                        title: f.title.clone(),
                        scenario: f.scenario.clone(),
                        rule: f.rule.clone(),
                        location: f.location.clone(),
                        status: ReviewFindingStatus::Open,
                    });
                }
            }
            uow.updated = Self::now_rfc3339();
        }
        self.flush();
        fixed
    }

    /// Accept one recorded reviewer finding as is, with the architect's reason. Only an
    /// `Open` finding can be accepted. Does NOT write the decision record or history line:
    /// the HTTP handler does, so it can report a failure of either.
    pub fn accept_review_finding(
        &self,
        story_id: &str,
        index: usize,
        by: &str,
        reason: &str,
    ) -> Result<RecordedReviewFinding, AcceptReviewFindingError> {
        let accepted = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .get_mut(story_id)
                .ok_or(AcceptReviewFindingError::NotFound)?;
            let rec = uow
                .review_findings
                .get_mut(index)
                .ok_or(AcceptReviewFindingError::NotFound)?;
            if !matches!(rec.status, ReviewFindingStatus::Open) {
                return Err(AcceptReviewFindingError::NotOpen);
            }
            rec.status = ReviewFindingStatus::Accepted {
                by: by.to_string(),
                reason: reason.to_string(),
                at: Self::now_rfc3339(),
            };
            let accepted = rec.clone();
            uow.updated = Self::now_rfc3339();
            accepted
        };
        self.flush();
        Ok(accepted)
    }

    /// Set (or clear) the branch for a story's UoW.
    pub fn set_branch(&self, story_id: &str, branch: Option<String>) {
        let mut map = self.mem.lock().expect("uow mutex poisoned");
        let uow = map
            .entry(story_id.to_string())
            .or_insert_with(|| UnitOfWork {
                ..UnitOfWork::keyed(story_id)
            });
        uow.branch = branch;
        uow.updated = Self::now_rfc3339();
        drop(map);
        self.flush();
    }

    /// Set (or clear) where a story's UoW came from. Creates the UoW if needed (the
    /// [`Self::set_branch`] idiom).
    pub fn set_source(&self, story_id: &str, source: Option<UowSource>) {
        let mut map = self.mem.lock().expect("uow mutex poisoned");
        let uow = map
            .entry(story_id.to_string())
            .or_insert_with(|| UnitOfWork::keyed(story_id));
        uow.source = source;
        uow.updated = Self::now_rfc3339();
        drop(map);
        self.flush();
    }

    /// Record one delta retest's verdict on a story's UoW and append a `retest` history entry
    /// saying so (`history_text`). Creates the UoW if needed.
    pub fn push_retest(&self, story_id: &str, evidence: RetestEvidence, history_text: &str) {
        let mut map = self.mem.lock().expect("uow mutex poisoned");
        let uow = map
            .entry(story_id.to_string())
            .or_insert_with(|| UnitOfWork::keyed(story_id));
        uow.retests.push(evidence);
        uow.history.push(HistoryEntry {
            ts: Self::now_rfc3339(),
            kind: "retest".to_string(),
            text: history_text.to_string(),
        });
        uow.updated = Self::now_rfc3339();
        drop(map);
        self.flush();
    }

    /// Set (or clear) the PR number + url for a story's UoW, creating it if needed,
    /// flushing to disk (mirrors [`Self::set_branch`]). Used both when the console opens
    /// a PR and when discovery backfills a PR opened directly in GitHub. Passing `None`
    /// for both clears the stored PR (e.g. after a closed PR is reconciled away).
    pub fn set_pr(&self, story_id: &str, pr_number: Option<u64>, pr_url: Option<String>) {
        let mut map = self.mem.lock().expect("uow mutex poisoned");
        let uow = map
            .entry(story_id.to_string())
            .or_insert_with(|| UnitOfWork {
                ..UnitOfWork::keyed(story_id)
            });
        uow.pr_number = pr_number;
        uow.pr_url = pr_url;
        uow.updated = Self::now_rfc3339();
        drop(map);
        self.flush();
    }

    /// Append an entry to the AI development history for a story's UoW.
    pub fn append_history(&self, story_id: &str, kind: &str, text: &str) {
        let mut map = self.mem.lock().expect("uow mutex poisoned");
        let uow = map
            .entry(story_id.to_string())
            .or_insert_with(|| UnitOfWork {
                ..UnitOfWork::keyed(story_id)
            });
        uow.history.push(HistoryEntry {
            ts: Self::now_rfc3339(),
            kind: kind.to_string(),
            text: text.to_string(),
        });
        uow.updated = Self::now_rfc3339();
        drop(map);
        self.flush();
    }
}
