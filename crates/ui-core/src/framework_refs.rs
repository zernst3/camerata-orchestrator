//! The Framework references block of the finding detail (#762): what the reviewer reads where they
//! decide a finding, which is what the client reads under it in the package.
//!
//! The references come over the wire already derived by the server from the inspection's rule
//! snapshot ([`FrameworkReferencesView`]); this module only decides what the block shows. Each
//! line is a reference's label, the exact text of the exported workbook cell (one label per
//! line), and the disclaimer follows once. A finding with no reference has no block at all: no
//! heading and no "none". The block holds no control: it is never editable, and a reference links
//! nowhere (its published title is the line's hover text).

use camerata_api_types::review_view::FrameworkReferencesView;

/// The block's heading, the workbook column's own name.
pub const HEADING: &str = "Framework references";

/// One line of the block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceLine {
    /// The label, word for word as the workbook cell prints it.
    pub text: String,
    /// The item's published title, whole, for the line's hover text.
    pub title: String,
}

/// The block as drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameworkRefsBlock {
    pub heading: &'static str,
    /// One per reference, in the order the server sent them (the package's order).
    pub lines: Vec<ReferenceLine>,
    /// The fixed disclaimer, once.
    pub disclaimer: String,
}

impl FrameworkRefsBlock {
    /// The lines' text joined one per line: what the exported workbook cell holds.
    pub fn cell_text(&self) -> String {
        self.lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// The block for `view`, or `None` when there is no reference to show.
pub fn block(view: Option<&FrameworkReferencesView>) -> Option<FrameworkRefsBlock> {
    let view = view.filter(|v| !v.references.is_empty())?;
    Some(FrameworkRefsBlock {
        heading: HEADING,
        lines: view
            .references
            .iter()
            .map(|r| ReferenceLine {
                text: r.label.clone(),
                title: r.title.clone(),
            })
            .collect(),
        disclaimer: view.note.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use camerata_api_types::review_view::FrameworkReferenceView;

    const NOTE: &str = "These references name the published framework items each finding \
                        relates to. They are material for your own review and say nothing about \
                        whether your product or organization follows any framework.";

    fn reference(
        name: &str,
        reference: &str,
        title: &str,
        relation: &str,
    ) -> FrameworkReferenceView {
        FrameworkReferenceView {
            framework: name.to_ascii_lowercase().replace(' ', "-"),
            framework_name: name.to_string(),
            reference: reference.to_string(),
            title: title.to_string(),
            url: "https://eur-lex.europa.eu/eli/reg/2024/1689/oj".to_string(),
            relation: relation.to_string(),
            label: format!("{name}, {reference} ({relation})"),
        }
    }

    fn view(refs: Vec<FrameworkReferenceView>) -> FrameworkReferencesView {
        FrameworkReferencesView {
            references: refs,
            note: NOTE.to_string(),
        }
    }

    #[test]
    fn a_mapped_finding_shows_its_reference_and_the_disclaimer_once() {
        let v = view(vec![reference(
            "EU AI Act",
            "Article 50",
            "Transparency obligations",
            "relates to",
        )]);
        let b = block(Some(&v)).expect("a block");
        assert_eq!(b.heading, "Framework references");
        assert_eq!(
            b.lines,
            [ReferenceLine {
                text: "EU AI Act, Article 50 (relates to)".to_string(),
                title: "Transparency obligations".to_string(),
            }]
        );
        assert_eq!(b.disclaimer, NOTE);
        assert_eq!(b.cell_text(), "EU AI Act, Article 50 (relates to)");
    }

    #[test]
    fn an_unmapped_finding_has_no_block_at_all() {
        assert_eq!(block(None), None);
        assert_eq!(block(Some(&view(Vec::new()))), None);
    }

    #[test]
    fn several_frameworks_keep_the_servers_order_one_line_each_and_one_disclaimer() {
        let v = view(vec![
            reference(
                "EU AI Act",
                "Article 9",
                "Risk management system",
                "evidence for",
            ),
            reference(
                "EU AI Act",
                "Article 50",
                "Transparency obligations",
                "relates to",
            ),
            reference(
                "NIST AI RMF",
                "MEASURE 2.7",
                "Security and resilience",
                "relates to",
            ),
        ]);
        let b = block(Some(&v)).expect("a block");
        let texts: Vec<&str> = b.lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "EU AI Act, Article 9 (evidence for)",
                "EU AI Act, Article 50 (relates to)",
                "NIST AI RMF, MEASURE 2.7 (relates to)",
            ]
        );
        assert_eq!(
            b.cell_text(),
            "EU AI Act, Article 9 (evidence for)\nEU AI Act, Article 50 (relates to)\n\
             NIST AI RMF, MEASURE 2.7 (relates to)"
        );
        assert_eq!(b.disclaimer, NOTE, "the disclaimer once, not once per line");
    }

    #[test]
    fn a_long_title_is_kept_whole_and_the_line_is_the_label_alone() {
        let title = "AI system security and resilience, as identified in the MAP function, are \
                     evaluated and documented, with the measurement approaches, their limits and \
                     the people responsible for them recorded for later review";
        let v = view(vec![reference(
            "NIST AI RMF",
            "MEASURE 2.7",
            title,
            "relates to",
        )]);
        let b = block(Some(&v)).expect("a block");
        assert_eq!(b.lines[0].title, title, "never cut");
        assert_eq!(b.lines[0].text, "NIST AI RMF, MEASURE 2.7 (relates to)");
    }
}
