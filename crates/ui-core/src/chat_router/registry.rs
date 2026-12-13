//! The one registry (#1136): every source the chat can ever draw on registers here once, and the
//! prompt assembler accepts content only as [`FetchedPiece`]s, which only [`Registry::fetch`]
//! can make. The "what this assistant can see" panel and the directory both come from this list.

use super::estimate_tokens;

/// One fetchable piece: an id, a one-line description and the text itself.
#[derive(Clone, Debug, PartialEq)]
pub struct PieceSpec {
    id: String,
    description: String,
    body: String,
    group: Option<(String, String)>,
}

impl PieceSpec {
    pub fn new(id: &str, description: &str, body: &str) -> Self {
        Self {
            id: id.to_string(),
            description: one_line(description),
            body: body.to_string(),
            group: None,
        }
    }

    /// Put the piece in a group (a heading with its sub-sections), so a crowded directory can
    /// list the group instead of every piece.
    #[must_use]
    pub fn in_group(mut self, id: &str, title: &str) -> Self {
        self.group = Some((id.to_string(), one_line(title)));
        self
    }

    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn description(&self) -> &str {
        &self.description
    }
    pub fn body(&self) -> &str {
        &self.body
    }
    pub fn tokens(&self) -> u64 {
        estimate_tokens(&self.body)
    }
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One source: a panel label, whether it is lit, whether it holds client material, its pieces.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    id: String,
    label: String,
    lit: bool,
    client_material: bool,
    pieces: Vec<PieceSpec>,
}

impl Source {
    pub fn new(
        id: &str,
        label: &str,
        lit: bool,
        client_material: bool,
        pieces: Vec<PieceSpec>,
    ) -> Self {
        Self {
            id: id.to_string(),
            label: label.to_string(),
            lit,
            client_material,
            pieces,
        }
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn label(&self) -> &str {
        &self.label
    }
    pub fn client_material(&self) -> bool {
        self.client_material
    }
    pub fn pieces(&self) -> &[PieceSpec] {
        &self.pieces
    }
    fn tokens(&self) -> u64 {
        self.pieces.iter().map(PieceSpec::tokens).sum()
    }
}

/// One line of the panel.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelRow {
    pub label: String,
    pub lit: bool,
}

/// Why a source could not register.
#[derive(Clone, Debug, PartialEq)]
pub enum RegistryError {
    DuplicateSource(String),
    DuplicatePiece(String),
}

/// Content that came out of the registry. There is no other constructor, so the assembler cannot
/// be handed text from anywhere else.
#[derive(Clone, Debug, PartialEq)]
pub struct FetchedPiece {
    id: String,
    description: String,
    text: String,
}

impl FetchedPiece {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn description(&self) -> &str {
        &self.description
    }
    pub fn text(&self) -> &str {
        &self.text
    }
}

/// The outcome of a fetch: the pieces, the ids refused (client material the chat may not send)
/// and the ids that name nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fetched {
    pieces: Vec<FetchedPiece>,
    refused: Vec<String>,
    unknown: Vec<String>,
}

impl Fetched {
    pub fn pieces(&self) -> &[FetchedPiece] {
        &self.pieces
    }
    pub fn refused(&self) -> &[String] {
        &self.refused
    }
    pub fn unknown(&self) -> &[String] {
        &self.unknown
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tier {
    Full,
    Groups,
    Summary,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Registry {
    sources: Vec<Source>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a source. Source ids and piece ids are unique across the registry.
    pub fn add_source(&mut self, source: Source) -> Result<(), RegistryError> {
        if self.sources.iter().any(|s| s.id == source.id) {
            return Err(RegistryError::DuplicateSource(source.id));
        }
        for p in &source.pieces {
            if self.piece(&p.id).is_some()
                || source.pieces.iter().filter(|q| q.id == p.id).count() > 1
            {
                return Err(RegistryError::DuplicatePiece(p.id.clone()));
            }
        }
        self.sources.push(source);
        Ok(())
    }

    pub fn sources(&self) -> &[Source] {
        &self.sources
    }

    fn piece(&self, id: &str) -> Option<(&Source, &PieceSpec)> {
        self.sources
            .iter()
            .find_map(|s| s.pieces.iter().find(|p| p.id == id).map(|p| (s, p)))
    }

    /// The panel rows, one per source, in registration order.
    pub fn panel_rows(&self) -> Vec<PanelRow> {
        self.sources
            .iter()
            .map(|s| PanelRow {
                label: s.label.clone(),
                lit: s.lit,
            })
            .collect()
    }

    /// The directory under the default budget.
    pub fn directory(&self, client_allowed: bool) -> String {
        self.directory_for_budget(client_allowed, super::DEFAULT_CHAT_CONTEXT_BUDGET)
    }

    /// The directory sized to fit its share of `budget`: every piece with its description and
    /// size; when that is too long the biggest source is listed by group, then by a single line.
    /// Client material is left out when the chat may not send it.
    pub fn directory_for_budget(&self, client_allowed: bool, budget: u64) -> String {
        let cap = budget * super::DIRECTORY_BUDGET_SHARE_PERCENT / 100;
        let visible: Vec<&Source> = self
            .sources
            .iter()
            .filter(|s| client_allowed || !s.client_material)
            .collect();
        let mut tiers = vec![Tier::Full; visible.len()];
        loop {
            let text = render_directory(&visible, &tiers);
            if estimate_tokens(&text) <= cap {
                return text;
            }
            // Coarsen the source whose listing is longest and not yet a single line.
            let widest = visible
                .iter()
                .enumerate()
                .filter(|(i, _)| tiers[*i] != Tier::Summary)
                .max_by_key(|(i, s)| render_source(s, tiers[*i]).len())
                .map(|(i, _)| i);
            match widest {
                Some(i) => {
                    tiers[i] = if tiers[i] == Tier::Full {
                        Tier::Groups
                    } else {
                        Tier::Summary
                    };
                }
                None => return text,
            }
        }
    }

    /// True when `id` names a piece, a group of pieces or a source.
    pub fn knows(&self, id: &str) -> bool {
        self.piece(id).is_some()
            || self.sources.iter().any(|s| s.id == id)
            || self
                .sources
                .iter()
                .flat_map(|s| s.pieces.iter())
                .any(|p| p.group.as_ref().is_some_and(|(g, _)| g == id))
    }

    /// Turn the ids a router picked into concrete piece ids. A piece id stands for itself; a group
    /// id for every piece in the group; a source id for the best keyword matches inside it.
    pub fn expand(&self, ids: &[String], question: &str, per_source: usize) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let add = |id: &str, out: &mut Vec<String>| {
            if !out.iter().any(|o| o == id) {
                out.push(id.to_string());
            }
        };
        for id in ids {
            if self.piece(id).is_some() {
                add(id, &mut out);
            } else if let Some(s) = self.sources.iter().find(|s| &s.id == id) {
                let mut best = super::router::keyword_in(s, question, per_source);
                if best.is_empty() {
                    // Naming a source never returns nothing: the first piece stands in.
                    best = s.pieces.iter().take(1).map(|p| p.id.clone()).collect();
                }
                for p in best {
                    add(&p, &mut out);
                }
            } else {
                let members: Vec<&PieceSpec> = self
                    .sources
                    .iter()
                    .flat_map(|s| s.pieces.iter())
                    .filter(|p| p.group.as_ref().is_some_and(|(g, _)| g == id))
                    .collect();
                if members.is_empty() {
                    add(id, &mut out);
                } else {
                    for p in members {
                        add(&p.id, &mut out);
                    }
                }
            }
        }
        out
    }

    /// Fetch exactly these pieces. Client material is refused (not fetched) when
    /// `client_allowed` is false; an id that names nothing is reported as unknown.
    pub fn fetch(&self, ids: &[String], client_allowed: bool) -> Fetched {
        let mut got = Fetched::default();
        for id in ids {
            if got.pieces.iter().any(|p| &p.id == id) {
                continue;
            }
            match self.piece(id) {
                None => got.unknown.push(id.clone()),
                Some((s, _)) if s.client_material && !client_allowed => {
                    got.refused.push(id.clone())
                }
                Some((_, p)) => got.pieces.push(FetchedPiece {
                    id: p.id.clone(),
                    description: p.description.clone(),
                    text: p.body.clone(),
                }),
            }
        }
        got
    }
}

fn render_source(s: &Source, tier: Tier) -> String {
    let mut out = String::new();
    match tier {
        Tier::Full => {
            for p in &s.pieces {
                out.push_str(&format!(
                    "- {} | {} | ~{}t\n",
                    p.id,
                    p.description,
                    p.tokens()
                ));
            }
        }
        Tier::Groups => {
            let mut seen: Vec<&str> = Vec::new();
            for p in &s.pieces {
                match &p.group {
                    Some((gid, title)) => {
                        if seen.contains(&gid.as_str()) {
                            continue;
                        }
                        seen.push(gid);
                        let (n, t) = s
                            .pieces
                            .iter()
                            .filter(|q| q.group.as_ref().is_some_and(|(g, _)| g == gid))
                            .fold((0usize, 0u64), |(n, t), q| (n + 1, t + q.tokens()));
                        out.push_str(&format!("- {gid} | {title} ({n} pieces) | ~{t}t\n"));
                    }
                    None => out.push_str(&format!(
                        "- {} | {} | ~{}t\n",
                        p.id,
                        p.description,
                        p.tokens()
                    )),
                }
            }
        }
        Tier::Summary => {
            out.push_str(&format!(
                "- {} | {} ({} pieces; name this id to get the best matches for the question) | ~{}t\n",
                s.id,
                s.label,
                s.pieces.len(),
                s.tokens()
            ));
        }
    }
    out
}

fn render_directory(visible: &[&Source], tiers: &[Tier]) -> String {
    let mut out = String::from("DIRECTORY (id | description | size):\n");
    for (i, s) in visible.iter().enumerate() {
        out.push_str(&format!("## {}\n", s.label));
        out.push_str(&render_source(s, tiers[i]));
    }
    out
}
