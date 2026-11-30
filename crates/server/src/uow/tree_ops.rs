use super::*;

impl UowStore {
    // ── Attachment methods ─────────────────────────────────────────────────────

    /// Add or replace a named attachment on a UoW. If an attachment with the same
    /// `name` already exists it is replaced (last-writer-wins per name). Persists.
    pub fn add_attachment(&self, story_id: &str, attachment: UowAttachment) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            if let Some(pos) = uow
                .attachments
                .iter()
                .position(|a| a.name == attachment.name)
            {
                uow.attachments[pos] = attachment;
            } else {
                uow.attachments.push(attachment);
            }
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Remove a named attachment from a UoW. Idempotent. Persists.
    pub fn remove_attachment(&self, story_id: &str, name: &str) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.attachments.retain(|a| a.name != name);
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Store (or replace) the AI-generated Mermaid diagram text for a UoW.
    /// Idempotent: calling again with a different text replaces the previous diagram.
    pub fn set_diagram(&self, story_id: &str, text: String) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.diagram = Some(text);
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Clear the stored diagram for a UoW. Idempotent when none is set.
    pub fn clear_diagram(&self, story_id: &str) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.diagram = None;
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    // ── Design-tree methods ────────────────────────────────────────────────────

    /// Create a blank DRAFT UoW that is a node in a design tree. Analogous to
    /// `create_blank_with_parent` but sets `node_type` (the schema type) and
    /// `draft_parent_id` (the parent node's draft story_id, forming the N-level
    /// tree pre-publish). The `authoring` state is initialized so the node can
    /// receive per-node author turns. Persists immediately.
    pub fn create_blank_design(
        &self,
        node_type: Option<String>,
        draft_parent_id: Option<String>,
        project_id: Option<String>,
    ) -> UnitOfWork {
        let id = format!("draft-{}", Self::next_draft_token());
        let now = Self::now_rfc3339();
        // A design node with NO draft parent IS the design root: stamp the explicit
        // marker + default the design status to draft. A child node (draft_parent_id
        // set) is never a root, so it carries neither.
        let is_design_root = draft_parent_id.is_none();
        let design_status = if is_design_root {
            Some("draft".to_string())
        } else {
            None
        };
        let uow = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = UnitOfWork {
                story_id: id.clone(),
                authoring: Some(AuthoringState::default()),
                node_type,
                draft_parent_id,
                project_id,
                is_design_root,
                design_status,
                updated: now,
                ..Default::default()
            };
            map.insert(id.clone(), uow.clone());
            uow
        };
        self.flush();
        uow
    }

    /// Replace the proposed children on a design node. Called after the design-mode
    /// author endpoint parses the AI's response. Clears any previously-dropped set (a
    /// fresh author turn recomputes both). Persists immediately.
    pub fn set_proposed_children(
        &self,
        story_id: &str,
        children: Vec<ProposedChild>,
    ) -> UnitOfWork {
        self.set_proposed_and_dropped_children(story_id, children, Vec::new())
    }

    /// Replace BOTH the kept (`proposed_children`) and dropped (`dropped_children`) sets
    /// on a design node in one write. The design-mode author endpoint computes the
    /// dropped set (children whose `node_type` is not allowed under this node's type) and
    /// the kept set (the remainder) and persists them together so the Design Canvas can
    /// render the drop as a visible outcome rather than showing nothing. Persists
    /// immediately.
    pub fn set_proposed_and_dropped_children(
        &self,
        story_id: &str,
        proposed: Vec<ProposedChild>,
        dropped: Vec<ProposedChild>,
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
            uow.proposed_children = proposed;
            uow.dropped_children = dropped;
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Replace the per-node publish repo assignment (`owner/repo` targets). An empty list
    /// means "not chosen yet"; publish then falls back to the design's project repos.
    /// Creates the UoW if needed. Returns the updated UoW. Persists immediately.
    pub fn set_publish_repos(&self, story_id: &str, repos: Vec<String>) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    authoring: Some(AuthoringState::default()),
                    ..UnitOfWork::keyed(story_id)
                });
            uow.publish_repos = repos;
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Walk the design tree rooted at `root_id` and return all nodes in BFS order
    /// (root first, then children at increasing depth). Returns an empty vec when the
    /// root is not found. Tracks visited ids to prevent infinite loops if a cycle is
    /// somehow present in the data.
    pub fn list_design_tree(&self, root_id: &str) -> Vec<UnitOfWork> {
        let map = self.mem.lock().expect("uow mutex poisoned");
        let root = match map.get(root_id) {
            Some(r) => r.clone(),
            None => return vec![],
        };
        let mut result = vec![root];
        let mut visited: std::collections::HashSet<String> =
            std::collections::HashSet::from([root_id.to_string()]);
        let mut to_expand: std::collections::VecDeque<String> =
            std::collections::VecDeque::from([root_id.to_string()]);
        while let Some(parent_id) = to_expand.pop_front() {
            for uow in map.values() {
                if uow.draft_parent_id.as_deref() == Some(parent_id.as_str())
                    && !visited.contains(&uow.story_id)
                {
                    visited.insert(uow.story_id.clone());
                    to_expand.push_back(uow.story_id.clone());
                    result.push(uow.clone());
                }
            }
        }
        result
    }

    /// Remove the node `node_id` and all its descendants from the design tree.
    /// Returns the list of removed story ids. Idempotent: removing a non-existent
    /// node returns an empty list.
    pub fn remove_design_subtree(&self, node_id: &str) -> Vec<String> {
        // Single lock acquisition: BFS to collect all ids, then remove them all.
        let mut map = self.mem.lock().expect("uow mutex poisoned");
        if !map.contains_key(node_id) {
            return vec![];
        }
        let mut ids = vec![node_id.to_string()];
        let mut visited: std::collections::HashSet<String> =
            std::collections::HashSet::from([node_id.to_string()]);
        let mut idx = 0;
        while idx < ids.len() {
            let parent = ids[idx].clone();
            for uow in map.values() {
                if uow.draft_parent_id.as_deref() == Some(parent.as_str())
                    && !visited.contains(&uow.story_id)
                {
                    visited.insert(uow.story_id.clone());
                    ids.push(uow.story_id.clone());
                }
            }
            idx += 1;
        }
        for id in &ids {
            map.remove(id);
        }
        drop(map);
        if !ids.is_empty() {
            self.flush();
        }
        ids
    }

    /// Enumerate the DESIGN ROOTS owned by `project_id`.
    ///
    /// A UoW qualifies iff it is a design root (`is_design_root == true`), has no
    /// `draft_parent_id` (defensive: a root never has a parent), and was created by
    /// this project (`project_id == Some(project_id)`). This deliberately excludes
    /// child design nodes, other projects' designs, and non-design draft UoWs. The
    /// caller sorts (the design-list endpoint sorts newest-first by `updated`).
    pub fn list_design_roots_for_project(&self, project_id: &str) -> Vec<UnitOfWork> {
        self.mem
            .lock()
            .expect("uow mutex poisoned")
            .values()
            .filter(|u| {
                u.is_design_root
                    && u.draft_parent_id.is_none()
                    && u.project_id.as_deref() == Some(project_id)
            })
            .cloned()
            .collect()
    }

    /// Return the design ROOT for `story_id`, or `None` when the id is not a known
    /// design root (unknown id, or a UoW that is not a design root). Used by the
    /// design-status and design-delete endpoints to 404 non-design ids.
    pub fn get_design_root(&self, story_id: &str) -> Option<UnitOfWork> {
        let map = self.mem.lock().expect("uow mutex poisoned");
        map.get(story_id).filter(|u| u.is_design_root).cloned()
    }

    /// Set the Design-Canvas status (`"draft"` | `"published"` | `"archived"`) on a
    /// design ROOT. Returns the updated root, or `None` when `story_id` is not a design
    /// root (so the caller can 404). Validation of the status STRING is the caller's job
    /// (the endpoint rejects unknown values with 400); this method trusts its input.
    /// Persists on success.
    pub fn set_design_status(&self, story_id: &str, status: &str) -> Option<UnitOfWork> {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map.get_mut(story_id).filter(|u| u.is_design_root)?;
            uow.design_status = Some(status.to_string());
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        Some(updated)
    }
}
