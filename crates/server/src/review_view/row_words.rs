//! One row and the flags of the groups it is in, for the chat assistant ([`crate::chat_words`]).

use camerata_api_types::review_view::SiteRow;

use super::ReviewComposer;
use crate::chat_words::GroupFlags;
use crate::report_export::tree_view::prose_flags_of;

impl ReviewComposer<'_> {
    /// The row with site key `key` as the table shows it, and the flags of each group above it
    /// that has any: the same flags the table's group rows count.
    pub(crate) fn row_with_group_flags(&self, key: &str) -> Option<(SiteRow, Vec<GroupFlags>)> {
        let f = self.report.findings.iter().find(|f| f.site_key == key)?;
        let groups = self
            .tree
            .iter()
            .flat_map(|tree| &tree.nodes)
            .filter(|n| f.group_path.contains(&n.id))
            .map(|n| GroupFlags {
                label: n.label.clone(),
                flags: n.flags.iter().cloned().chain(prose_flags_of(n)).collect(),
            })
            .filter(|g| !g.flags.is_empty())
            .collect();
        Some((self.site_row(f), groups))
    }
}
