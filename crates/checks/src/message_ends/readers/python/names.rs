//! Which text a name is in Python, also through a constant of this or another file.

use super::uses::is_name;
use super::*;
use crate::message_ends::pattern::Piece;

/// Constants that lead to other constants.
const MAX_HOPS: usize = 5;

impl<'t> Walk<'t> {
    /// The name an expression stands for. What it was read from counts as read.
    pub(super) fn name_of(&mut self, file: usize, node: Node<'t>) -> Pattern {
        let first = (file, node.start_byte());
        let pattern = self.pattern(file, node, first, MAX_HOPS);
        pattern.unwrap_or_else(Pattern::open)
    }

    fn mark(&mut self, file: usize, node: Node<'_>) {
        self.read[file].push((node.start_byte(), node.end_byte()));
    }

    pub(super) fn mark_read(&mut self, file: usize, node: Node<'_>) {
        self.mark(file, node);
    }

    fn pattern(
        &mut self,
        file: usize,
        node: Node<'t>,
        first: (usize, usize),
        left: usize,
    ) -> Option<Pattern> {
        let left = left.checked_sub(1)?;
        match node.kind() {
            "string" => {
                if (file, node.start_byte()) == first {
                    self.mark(file, node);
                }
                Some(pieces(&self.files[file], node))
            }
            "concatenated_string" => {
                if (file, node.start_byte()) == first {
                    self.mark(file, node);
                }
                let parts = named_children(node);
                let parts: Vec<Pattern> = parts
                    .iter()
                    .map(|p| pieces(&self.files[file], *p))
                    .collect();
                Some(Pattern::new(parts.iter().flat_map(|p| p.pieces().to_vec())))
            }
            "parenthesized_expression" => {
                let inner = named_children(node).first().copied()?;
                self.pattern(file, inner, (file, inner.start_byte()), left)
            }
            "identifier" => {
                let (target, name) = self.names_in(file, node)?;
                let value = self.files[target].scopes.constant(None, name)?;
                self.constant_read(target, value, name, first, left)
            }
            "attribute" => {
                // `Events.PAID.value` of an enum.
                let object = node.child_by_field_name("object")?;
                let key = self.files[file].text(node.child_by_field_name("attribute")?);
                if key == "value" && object.kind() == "attribute" {
                    return self.pattern(file, object, first, left);
                }
                if let Some((target, name)) = self.names_in(file, node) {
                    if let Some(value) = self.files[target].scopes.constant(None, name) {
                        return self.constant_read(target, value, name, first, left);
                    }
                }
                let (target, class) = self.names_in(file, object)?;
                let value = self.files[target].scopes.constant(Some(class), key)?;
                self.constant_read(target, value, key, first, left)
            }
            _ => None,
        }
    }

    fn constant_read(
        &mut self,
        file: usize,
        value: Node<'t>,
        name: &str,
        first: (usize, usize),
        left: usize,
    ) -> Option<Pattern> {
        let found = self.pattern(file, value, first, left)?;
        let at = (file, value.start_byte(), value.end_byte());
        let known = self.constants.entry(at);
        let constant = known.or_insert_with(|| Constant {
            name: name.to_string(),
            uses: HashSet::new(),
        });
        constant.uses.insert(first);
        Some(found)
    }

    /// A constant whose every use was read as a name is no other text. Any other use of it may be
    /// another end.
    pub(super) fn mark_constants(&mut self) {
        for ((file, from, to), Constant { name, uses }) in std::mem::take(&mut self.constants) {
            let all_read = self.files.iter().enumerate().all(|(at, of)| {
                of.names
                    .get(name.as_str())
                    .into_iter()
                    .flatten()
                    .filter(|node| of.may_be_constant(**node, at == file))
                    .all(|node| {
                        // `events.PAID` was read at its first letter.
                        let mut start = *node;
                        while let Some(up) = start.parent().filter(|up| up.kind() == "attribute") {
                            start = up;
                        }
                        uses.contains(&(at, start.start_byte()))
                    })
            });
            if all_read {
                self.read[file].push((from, to));
            }
        }
    }
}

impl<'t> File<'t> {
    /// Whether an identifier may be a use of the constant of its name, which stands in this file or
    /// in another one.
    fn may_be_constant(&self, node: Node<'t>, is_here: bool) -> bool {
        let Some(up) = node.parent() else {
            return false;
        };
        let is_field = |field: &str| up.child_by_field_name(field) == Some(node);
        if up.kind() == "attribute" && is_field("attribute") {
            return true;
        }
        let is_said = matches!(up.kind(), "global_statement" | "nonlocal_statement");
        if !is_name(node) || is_said || up.kind() == "assignment" && is_field("left") {
            return false;
        }
        let name = self.text(node);
        match self.scopes.around(node, name) {
            Some(scope) => {
                let is_class = scope.kind() == "class_definition";
                is_class || !self.scopes.is_own(Some(scope.start_byte()), name)
            }
            None => is_here || !self.scopes.is_own(None, name),
        }
    }
}

/// The text of a string: `"paid"`, `f"order:{kind}"`.
fn pieces(file: &File<'_>, string: Node<'_>) -> Pattern {
    if string.kind() != "string" {
        return Pattern::open();
    }
    let mut found = Vec::new();
    for part in named_children(string) {
        match part.kind() {
            "string_content" => {
                let is_plain = named_children(part).is_empty();
                found.push(match is_plain {
                    true => Piece::Text(file.text(part).to_string()),
                    false => Piece::Open,
                });
            }
            "interpolation" => found.push(Piece::Open),
            _ => {}
        }
    }
    Pattern::new(found)
}
