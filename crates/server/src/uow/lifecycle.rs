use super::*;

impl UowStore {
    // ── 3-phase cockpit state (intake / investigation / development / meta) ──────

    /// Set the Intake free-text context for the investigation agent (3-phase doc §3).
    /// Creates the UoW if needed. Returns the updated UoW. Persists.
    pub fn set_intake_context(&self, story_id: &str, context: &str) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.intake.context = context.to_string();
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Replace the per-story repo/branch scope (R6). Out-of-scope repos are dropped from
    /// the in-scope set entirely (the absence of a repo IS its out-of-scope state). Creates
    /// the UoW if needed. Returns the updated UoW. Persists.
    ///
    /// # Errors
    ///
    /// When any scoped repository is not an `OWNER/REPO` coordinate
    /// ([`camerata_api_types::uow::validate_repo_name`]); nothing is recorded.
    pub fn set_intake_repos(
        &self,
        story_id: &str,
        repos: Vec<RepoScope>,
    ) -> Result<UnitOfWork, String> {
        for scope in &repos {
            camerata_api_types::uow::validate_repo_name(&scope.repo)?;
        }
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.intake.repos = repos;
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        Ok(updated)
    }

    /// Append one turn to the investigation/refinement agent chat transcript (3-phase
    /// doc §4). `role` is `"user"` or `"agent"`. Creates the UoW if needed. Returns the
    /// updated UoW. Persists.
    pub fn append_investigation_chat(&self, story_id: &str, role: &str, text: &str) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.investigation.chat.push(ChatTurn {
                role: role.to_string(),
                text: text.to_string(),
            });
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Set the prose interface contract + the `crosses_boundary` flag (R3.g / §4.6).
    /// Creates the UoW if needed. Returns the updated UoW. Persists.
    pub fn set_contract(
        &self,
        story_id: &str,
        contract: &str,
        crosses_boundary: bool,
    ) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.investigation.contract = contract.to_string();
            uow.investigation.crosses_boundary = crosses_boundary;
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Append one turn to the development agent chat transcript (3-phase doc §5). `role`
    /// is `"user"` or `"agent"`. Creates the UoW if needed. Returns the updated UoW. Persists.
    pub fn append_development_chat(&self, story_id: &str, role: &str, text: &str) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.development.chat.push(ChatTurn {
                role: role.to_string(),
                text: text.to_string(),
            });
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Update the 3-phase cockpit meta (viewed phase + per-phase finished flags +
    /// done/archived). Each argument is `Option`: `None` leaves that field unchanged so a
    /// single endpoint can patch any subset (3-phase doc §2 / §7). Creates the UoW if
    /// needed. Returns the updated UoW. Persists.
    #[allow(clippy::too_many_arguments)]
    pub fn set_meta(
        &self,
        story_id: &str,
        viewed_phase: Option<PhaseTab>,
        intake_finished: Option<bool>,
        investigation_finished: Option<bool>,
        development_finished: Option<bool>,
        done: Option<bool>,
    ) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            if let Some(p) = viewed_phase {
                uow.meta.viewed_phase = p;
            }
            if let Some(b) = intake_finished {
                uow.meta.intake_finished = b;
            }
            if let Some(b) = investigation_finished {
                uow.meta.investigation_finished = b;
            }
            if let Some(b) = development_finished {
                uow.meta.development_finished = b;
            }
            if let Some(b) = done {
                uow.meta.done = b;
            }
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Record an architect's sign-off on a story's governed run (issue #21). Sets the
    /// `sign_off` and also appends a `sign_off` history entry so the act shows in the
    /// AI development timeline. Returns the updated UoW. Camerata never calls this on
    /// its own — it is driven solely by the explicit sign-off action.
    pub fn sign_off(
        &self,
        story_id: &str,
        by: &str,
        run_id: &str,
        note: Option<&str>,
    ) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let sign_off = SignOff {
            ts: now.clone(),
            by: by.to_string(),
            run_id: run_id.to_string(),
            note: note.map(|s| s.to_string()),
        };
        let history_text = match note.filter(|n| !n.trim().is_empty()) {
            Some(n) => format!("Run {run_id} signed off by {by}: {n}"),
            None => format!("Run {run_id} signed off by {by}"),
        };
        // ── BUG-UOW-3 fix: capture the frozen decision snapshot atomically ────
        //
        // The hook (PROC-STORY-DOCS-1) must receive the decision set that gated the
        // sign-off. Previously `decisions_for` was called AFTER the mutex was released
        // and the flush was done; a concurrent `set_decisions` between the flush and
        // the `decisions_for` call could update `uow.decisions`, so the hook saw
        // decisions that DIDN'T gate the sign-off event. For an audit system this is a
        // coherence bug: the `StoryCompletion` could describe a different decision set
        // than what the gate evaluated.
        //
        // Fix: capture `uow.decisions.clone()` INSIDE the same mutex block where the
        // sign-off is written, before the lock is released. The hook then receives this
        // frozen snapshot regardless of any concurrent writes that happen after the lock.
        let (mut updated, decisions_snapshot) = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.sign_off = Some(sign_off.clone());
            // ── BUG-9 fix: propagate sign-off into the durable evidence record ───
            // Previously only the PR-comment clone (`evidence_for_pr` in lib.rs)
            // received the sign-off; the UoW's own `evidence` field kept `sign_off:
            // None` and the pre-sign-off hash. A QA reviewer reading `uow.evidence`
            // directly (via the cockpit or any downstream verifier) saw evidence with
            // the sign-off absent. Fix: update the persisted evidence in-place and
            // recompute its hash so the durable record is the authoritative signed-off
            // state. The lib.rs PR-comment clone then reads the already-set sign-off
            // off `uow.sign_off` and may redundantly call `set_sign_off` — that is
            // idempotent so the redundancy is harmless.
            if let Some(ev) = uow.evidence.as_mut() {
                ev.set_sign_off(&sign_off);
                ev.compute_hash();
            }
            // Advance the lifecycle stage to SignedOff when the UoW is at AwaitingQa
            // (the legal point). Sign-off is the explicit, never-automatic QA gate; if
            // the stage is somewhere else (e.g. a manual sign-off before the stage was
            // driven there) we still record the sign-off but leave the stage, since the
            // pure state machine forbids the jump and we never fabricate a transition.
            if let Ok(next) = uow.stage.sign_off() {
                let from = uow.stage;
                uow.stage = next;
                uow.history.push(HistoryEntry {
                    ts: now.clone(),
                    kind: "stage".to_string(),
                    text: format!("Stage advanced: {} → {}", from.label(), next.label()),
                });
            }
            uow.history.push(HistoryEntry {
                ts: now.clone(),
                kind: "sign_off".to_string(),
                text: history_text,
            });
            uow.updated = now;
            // Freeze the decision set atomically with the sign-off (BUG-UOW-3).
            let snapshot = uow.decisions.clone();
            (uow.clone(), snapshot)
        };
        self.flush();

        // ── Post-story documentation hook (PROC-STORY-DOCS-1) ────────────────
        // The sign-off is already persisted above. The hook runs best-effort:
        // a doc-write failure is logged to stderr but never propagates so the
        // caller always receives the signed-off UoW regardless of hook outcome.
        if let Some(hook) = &self.post_story_hook {
            // Use the frozen decision snapshot captured atomically at sign-off time
            // (BUG-UOW-3). Do NOT re-read via decisions_for here: any concurrent
            // set_decisions call after the mutex was released would produce a snapshot
            // that no longer matches what the gate evaluated.
            let decisions = decisions_snapshot;
            // Derive a run summary from the most recent gate provenance stamped on
            // the UoW. If no provenance exists yet, produce a minimal summary.
            let run_summary = updated
                .gate_provenance
                .as_ref()
                .map(|p| {
                    format!(
                        "Run {} completed (mode: {}): {} allowed, {} denied ({} bounces).",
                        p.run_id, p.mode, p.allow_count, p.deny_count, p.total_bounces
                    )
                })
                .unwrap_or_else(|| format!("Story {} signed off.", story_id));
            let workspace_root = self
                .workspace_root
                .clone()
                .unwrap_or_else(|| PathBuf::from("."));
            let completion = StoryCompletion {
                story_id: story_id.to_string(),
                decisions,
                run_summary,
                workspace_root,
                signed_off_at: updated
                    .sign_off
                    .as_ref()
                    .map(|s| s.ts.clone())
                    .unwrap_or_else(Self::now_rfc3339),
            };
            match hook.emit(&completion) {
                Ok(files) if !files.is_empty() => {
                    // Record the emitted file paths in the UoW history so the
                    // architect can see where the drafts landed.
                    let paths = files
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", ");
                    let summary = format!("Story docs emitted (DRAFT): {paths}");
                    self.append_history(story_id, "story_docs", &summary);
                    // Re-read after the history append so the returned UoW
                    // reflects the doc-emit history entry.
                    updated = self.get_or_create(story_id);
                }
                Ok(_) => {
                    // Empty result: either an INTENTIONAL no-op (mechanical-minimum) or a
                    // RECOGNIZED-BUT-UNIMPLEMENTED convention (living-central-docs /
                    // adr-per-change). For the latter, record an honest history line so
                    // sign-off never silently claims documentation was handled when the hook
                    // emitted nothing (PROC-STORY-DOCS-1). Intentional no-ops record nothing.
                    if let Some(notice) = hook.unimplemented_notice() {
                        self.append_history(story_id, "story_docs", &notice);
                        // Re-read so the returned UoW reflects the honest history entry.
                        updated = self.get_or_create(story_id);
                    }
                }
                Err(e) => {
                    // Hook failure is non-fatal: the sign-off is already persisted.
                    // Log to stderr and continue.
                    crate::print::errln!(
                        "[camerata] post-story doc hook failed for {story_id}: {e:#}"
                    );
                }
            }
        }

        updated
    }

    // ── lifecycle (Pillar 2) ────────────────────────────────────────────────────

    /// Replace the full set of decision records for a story's UoW. Used when the
    /// investigation phase surfaces (or the architect approves/rejects) decisions; the
    /// governed-dev gate reads these to decide whether development may start.
    ///
    /// When an [`ArtifactStore`] is attached, this ALSO records the new decision set as
    /// a fresh revision in the central store (ROUTE-A) so the per-story decision history
    /// is queryable + versioned. The inline `decisions` field is kept in sync as the
    /// read cache + back-compat carrier.
    pub fn set_decisions(&self, story_id: &str, decisions: Vec<DecisionRecord>) -> UnitOfWork {
        let now = Self::now_rfc3339();
        // Persist to the artifact store first (best-effort) so the durable history is
        // recorded; the in-memory/JSON write below is the authoritative read cache.
        self.persist_decisions(story_id, &decisions);
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.decisions = decisions;
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// The current decision set for a story, read THROUGH the artifact store when one
    /// is attached (the source of truth for decision history), falling back to the
    /// inline `decisions` cache otherwise.
    ///
    /// On the store-backed path this also performs the one-time hydrate of any inline
    /// decisions loaded from an older `uow.json` that have no store revision yet, so the
    /// migration is lazy and lossless: the first read of a legacy UoW seeds the store.
    /// The returned set is the authoritative decision state the gate should use.
    ///
    /// # Concurrency fixes (BUG-UOW-2)
    ///
    /// The previous implementation acquired the in-memory mutex twice: once in
    /// `get_or_create` (released) and again when syncing `from_store` back into the
    /// inline cache. Between those two acquisitions a concurrent `set_decisions` could
    /// update `uow.decisions`; the second lock then overwrote that concurrent write with
    /// the stale `from_store` snapshot (TOCTOU race).
    ///
    /// Fix: the inline snapshot and the cache-sync write now happen inside a single
    /// lock scope. The store read (async, via `block_on_artifacts`) intentionally
    /// happens OUTSIDE the lock (blocking under the mutex would deadlock), but the
    /// cache write compares against the CURRENT in-memory decisions (re-read under the
    /// lock) rather than the snapshot taken before the store read.
    ///
    /// # Store round-trip deduplication (BUG-UOW-4)
    ///
    /// `hydrate_inline_decisions_into_store` returns the store-side decision set it
    /// already loaded during the idempotency check, so `decisions_for` reuses that
    /// result instead of issuing a second `load_decisions_from_store` query.
    pub fn decisions_for(&self, story_id: &str) -> Vec<DecisionRecord> {
        // ROUTES-8: this is a READ (the decisions-review GET calls it), so it must NOT
        // create a UoW for an unknown/typo'd id. Snapshot the inline cache without inserting;
        // an absent story yields an empty decisions slice (and the store branch below, if
        // any, hydrates real decisions on demand).
        let inline = {
            let map = self.mem.lock().expect("uow mutex poisoned");
            map.get(story_id)
                .map(|uow| uow.decisions.clone())
                .unwrap_or_default()
        };
        if self.artifacts.is_none() {
            return inline;
        }
        // Lazy back-compat migration: seed the store from legacy inline decisions.
        // Returns the current store contents (either pre-existing or the just-written
        // inline slice), avoiding a second store round-trip (BUG-UOW-4).
        let from_store_opt = match self.hydrate_inline_decisions_into_store(story_id, &inline) {
            Some(from_hydrate) => Some(from_hydrate),
            // No hydrate ran (empty inline or just seeded — no revision existed):
            // fall through to a direct store read.
            None => self.load_decisions_from_store(story_id),
        };
        match from_store_opt {
            Some(from_store) => {
                // Keep the inline cache coherent with the store's source of truth so a
                // subsequent `uow.json` flush reflects the same decisions.
                // Compare against the CURRENT in-memory decisions inside a fresh lock
                // acquisition to avoid overwriting a concurrent `set_decisions` write
                // (BUG-UOW-2).
                {
                    let mut map = self.mem.lock().expect("uow mutex poisoned");
                    if let Some(uow) = map.get_mut(story_id) {
                        if uow.decisions != from_store {
                            uow.decisions.clone_from(&from_store);
                        }
                    }
                }
                self.flush();
                from_store
            }
            None => inline,
        }
    }

    // ── investigation notes (ROUTE-A) ───────────────────────────────────────────

    /// Persist a story's investigation note into the central [`ArtifactStore`] as a new
    /// revision (ROUTE-A), keyed by the `"{story_id}/investigation"` artifact id with
    /// actor + op provenance. One investigation note exists per story; each save is a
    /// new revision so the architect can diff the agent's first draft against revisions.
    ///
    /// Returns the recorded revision's version number on success, or `None` when no
    /// artifact store is attached (the investigation phase is store-backed only — unlike
    /// decisions, there is no inline-on-the-UoW fallback home for the note).
    ///
    /// The `actor` recorded is derived from the note's own provenance so a
    /// `mark_reviewed` save is attributed to the architect and an authoring save to the AI.
    pub fn set_investigation_note(&self, note: &InvestigationArtifact) -> Option<i64> {
        let artifacts = self.artifacts.clone()?;
        let aid = investigation_artifact_id(&note.story_id);
        let payload = encode(note).ok()?;
        let actor = match note.provenance.actor {
            camerata_worktracker::investigation::RevisionActor::User => EditActor::User,
            camerata_worktracker::investigation::RevisionActor::Ai => EditActor::Ai,
        };
        let now = chrono::Utc::now();
        let rev = self.block_on_artifacts(async move {
            let existing = artifacts
                .current_artifact(UOW_ARTIFACT_PROJECT, ArtifactKind::InvestigationNote, &aid)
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
                    ArtifactKind::InvestigationNote,
                    &aid,
                    actor,
                    op,
                    payload,
                    now,
                ))
                .await
                .ok()
        })??;
        Some(rev.version)
    }

    /// Mark a story's current investigation note as REVIEWED by the architect, persisting
    /// the reviewed copy as a new revision (provenance → User) and appending a history
    /// entry. This is the ROUTE-B check the development gate relies on alongside the
    /// decision gate.
    ///
    /// Returns a [`ReviewOutcome`] so callers can distinguish the idempotent
    /// already-reviewed case (still a success) from the error case where no note exists
    /// to review at all.
    pub fn mark_investigation_reviewed(&self, story_id: &str) -> ReviewOutcome {
        let Some(note) = self.investigation_note_for(story_id) else {
            return ReviewOutcome::NoNote;
        };
        if note.reviewed {
            // Idempotent: already reviewed, so no new revision, but this is a success.
            return ReviewOutcome::AlreadyReviewed;
        }
        let reviewed = note.mark_reviewed(chrono::Utc::now());
        let Some(version) = self.set_investigation_note(&reviewed) else {
            return ReviewOutcome::NoNote;
        };
        self.append_history(
            story_id,
            "note",
            "Investigation note marked reviewed by the architect.",
        );
        ReviewOutcome::NewlyReviewed(version)
    }

    /// Read a story's current investigation note from the central [`ArtifactStore`],
    /// or `None` when no store is attached, no note has been recorded, or the latest
    /// revision is a deletion.
    pub fn investigation_note_for(&self, story_id: &str) -> Option<InvestigationArtifact> {
        let artifacts = self.artifacts.clone()?;
        let aid = investigation_artifact_id(story_id);
        let rev = self.block_on_artifacts(async move {
            artifacts
                .current_artifact(UOW_ARTIFACT_PROJECT, ArtifactKind::InvestigationNote, &aid)
                .await
                .ok()
                .flatten()
        })??;
        rev.decode::<InvestigationArtifact>().ok()
    }

    /// Apply a pure stage transition to a story's UoW, persisting the new stage and
    /// appending a `stage` history entry on success. On failure the UoW is unchanged
    /// and the [`TransitionError`] is returned so the caller can surface exactly why
    /// the move was blocked.
    ///
    /// `transition` is the pure function from the current [`UowStage`] to the next one
    /// (e.g. `|s| s.begin_investigation()`), so all the rule enforcement lives in
    /// [`crate::lifecycle`] and this method only owns the persistence + history.
    fn apply_transition<F>(
        &self,
        story_id: &str,
        transition: F,
    ) -> Result<UnitOfWork, TransitionError>
    where
        F: FnOnce(UowStage) -> Result<UowStage, TransitionError>,
    {
        let now = Self::now_rfc3339();
        let result = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            match transition(uow.stage) {
                Ok(next) => {
                    let from = uow.stage;
                    uow.stage = next;
                    uow.history.push(HistoryEntry {
                        ts: now.clone(),
                        kind: "stage".to_string(),
                        text: format!("Stage advanced: {} → {}", from.label(), next.label()),
                    });
                    uow.updated = now;
                    Ok(uow.clone())
                }
                Err(e) => Err(e),
            }
        };
        if result.is_ok() {
            self.flush();
        }
        result
    }

    /// Intake → Investigating. See [`UowStage::begin_investigation`].
    pub fn begin_investigation(&self, story_id: &str) -> Result<UnitOfWork, TransitionError> {
        self.apply_transition(story_id, |s| s.begin_investigation())
    }

    /// Investigating → DecisionsApproved, gated by the UoW's current decision records.
    /// See [`UowStage::approve_decisions`].
    pub fn approve_decisions(&self, story_id: &str) -> Result<UnitOfWork, TransitionError> {
        // Read the decisions THROUGH the artifact store (the source of truth) when one
        // is attached, falling back to the inline cache otherwise. The transition then
        // re-locks; cloning is cheap relative to correctness.
        let decisions = self.decisions_for(story_id);
        self.apply_transition(story_id, |s| s.approve_decisions(&decisions))
    }

    /// DecisionsApproved → Development, re-checking the decision gate. See
    /// [`UowStage::start_development`]. Returns the [`TransitionError`] (so the run
    /// start can block + surface why) when the gate is not satisfied.
    pub fn start_development(&self, story_id: &str) -> Result<UnitOfWork, TransitionError> {
        let decisions = self.decisions_for(story_id);
        self.apply_transition(story_id, |s| s.start_development(&decisions))
    }

    /// Development → AwaitingQa. See [`UowStage::finish_development`].
    pub fn finish_development(&self, story_id: &str) -> Result<UnitOfWork, TransitionError> {
        self.apply_transition(story_id, |s| s.finish_development())
    }

    /// Attach the SOC-2 evidence record from a completed governed run onto a story's UoW
    /// (issue #53). Appends an `evidence` history entry so the act is visible in the
    /// AI development timeline. Does NOT change the stage.
    ///
    /// If the evidence record contains a critical scoped-scan finding, that sets a
    /// blocking signal on the UoW (readable via [`UnitOfWork::is_sign_off_blocked`]).
    /// The sign-off handler enforces this block: a Critical finding requires an explicit
    /// waive-with-reason before the `AwaitingQa → SignedOff` transition is allowed.
    pub fn attach_evidence(
        &self,
        story_id: &str,
        evidence: crate::evidence::UowEvidenceRecord,
    ) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let has_critical = evidence.is_sign_off_blocked();
        let summary =
            format!(
            "SOC-2 evidence record attached for run {}: {} gate event(s), {} scoped finding(s){}.",
            evidence.run_id,
            evidence.history.len(),
            evidence.scoped_scan.as_ref().map(|s| s.total_findings).unwrap_or(0),
            if has_critical { " — CRITICAL finding blocks sign-off" } else { "" },
        );
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.evidence = Some(evidence);
            uow.history.push(HistoryEntry {
                ts: now.clone(),
                kind: "evidence".to_string(),
                text: summary,
            });
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Stamp the frozen gate provenance from a completed run onto a story's UoW and
    /// append a `provenance` history entry. The durable QA-review record (the in-memory
    /// run may be gone; this survives). Does NOT change the stage — call
    /// [`Self::finish_development`] for that.
    ///
    /// Asserts (debug only, BUG-10) that `provenance.total_bounces == provenance.deny_count`.
    /// Prefer [`GateProvenance::new`] over struct literals to prevent mismatches.
    pub fn record_gate_provenance(&self, story_id: &str, provenance: GateProvenance) -> UnitOfWork {
        // BUG-10: total_bounces and deny_count must be identical (same semantic; different
        // vocabulary). Assert in debug mode to catch callers that set them inconsistently.
        debug_assert_eq!(
            provenance.total_bounces, provenance.deny_count,
            "GateProvenance invariant violated: total_bounces ({}) != deny_count ({}). \
             Use GateProvenance::new() to build provenance records.",
            provenance.total_bounces, provenance.deny_count,
        );
        let now = Self::now_rfc3339();
        let summary = format!(
            "Gate provenance recorded for {}: {} allowed, {} denied ({} bounces).",
            provenance.run_id,
            provenance.allow_count,
            provenance.deny_count,
            provenance.total_bounces
        );
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.gate_provenance = Some(provenance);
            uow.history.push(HistoryEntry {
                ts: now.clone(),
                kind: "provenance".to_string(),
                text: summary,
            });
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }
}
