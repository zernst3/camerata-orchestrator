//! The text that `select()` takes: columns, and the tables reached through this one with columns of
//! their own. The grammar is the one of PostgREST:
//! `id, total:amount::text, meta->>tier, customer:customers!orders_customer_fkey(name)`.

/// The number of rows, unless a column has this name.
pub(super) const TOTAL: &str = "count";

/// The columns and tables that a text names.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Selected {
    pub(super) columns: Vec<String>,
    /// It asks for every column (`*`), so the names are not in the text.
    pub(super) every: bool,
    /// It asks for the number of rows in the way of older versions: `count`, without brackets.
    pub(super) total: bool,
    pub(super) tables: Vec<Reached>,
}

/// A table in the text of another one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Reached {
    pub(super) alias: Option<String>,
    pub(super) name: String,
    /// What the text says of the way there: `orders_customer_fkey` of `customers!orders_customer_fkey`.
    pub(super) hint: Option<String>,
    pub(super) selected: Selected,
}

/// Read the text. `None` when a part of it is not in the grammar.
pub(super) fn read(text: &str) -> Option<Selected> {
    let mut reader = Reader {
        text: without_space(text),
        at: 0,
        depth: 0,
    };
    let selected = reader.list()?;
    (reader.at == reader.text.len()).then_some(selected)
}

/// The client takes out every space that stands in no quotes.
fn without_space(text: &str) -> Vec<char> {
    let mut quoted = false;
    text.chars()
        .filter(|c| {
            quoted ^= *c == '"';
            quoted || !c.is_whitespace()
        })
        .collect()
}

/// Tables inside tables that are read. No app comes near it.
const MAX_DEPTH: usize = 20;

struct Reader {
    text: Vec<char>,
    at: usize,
    depth: usize,
}

impl Reader {
    fn is(&self, sign: &str) -> bool {
        let here = self.text[self.at..].iter();
        here.take(sign.len()).copied().eq(sign.chars())
    }

    fn take(&mut self, sign: &str) -> bool {
        let here = self.is(sign);
        if here {
            self.at += sign.len();
        }
        here
    }

    fn name(&mut self) -> Option<String> {
        let rest = &self.text[self.at..];
        let (name, length) = if rest.first() == Some(&'"') {
            let inside: String = rest[1..].iter().take_while(|c| **c != '"').collect();
            let length = inside.chars().count() + 2;
            (inside, length)
        } else {
            let is_part = |c: &&char| c.is_alphanumeric() || matches!(**c, '_' | '$');
            let name: String = rest.iter().take_while(is_part).collect();
            let length = name.chars().count();
            (name, length)
        };
        let fits = !name.is_empty() && length <= rest.len();
        fits.then(|| {
            self.at += length;
            name
        })
    }

    /// Up to the end of the text or the bracket that closes this list.
    fn list(&mut self) -> Option<Selected> {
        let mut found = Selected::default();
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return None;
        }
        while self.at < self.text.len() && !self.is(")") {
            self.item(&mut found)?;
            if !self.take(",") {
                break;
            }
        }
        self.depth -= 1;
        Some(found)
    }

    fn item(&mut self, found: &mut Selected) -> Option<()> {
        if self.take("*") {
            found.every = true;
            return Some(());
        }
        let is_spread = self.take("...");
        let mut name = self.name()?;
        let mut alias = None;
        if self.is(":") && !self.is("::") {
            self.take(":");
            alias = Some(std::mem::replace(&mut name, self.name()?));
        }
        // `customers!inner`, `customers!orders_customer_fkey!left`
        let mut hint = None;
        let mut is_joined = false;
        while self.take("!") {
            let written = self.name()?;
            is_joined = true;
            // How the rows are joined says nothing of the way.
            if !matches!(written.as_str(), "inner" | "left") {
                hint = Some(written);
            }
        }
        if self.take("(") {
            if name == TOTAL && self.take(")") {
                return self.cast();
            }
            let selected = self.list()?;
            if !self.take(")") {
                return None;
            }
            found.tables.push(Reached {
                alias,
                name,
                hint,
                selected,
            });
            return Some(());
        }
        if is_spread || is_joined {
            return None;
        }
        // `meta->address->>city`: what follows is inside the value.
        while self.take("->>") || self.take("->") {
            self.take("-");
            self.name()?;
        }
        self.cast()?;
        // `total.sum()`
        if self.take(".") {
            self.name()?;
            if !self.take("()") {
                return None;
            }
        }
        self.cast()?;
        if name == TOTAL {
            found.total = true;
        } else {
            found.columns.push(name);
        }
        Some(())
    }

    fn cast(&mut self) -> Option<()> {
        if self.take("::") {
            self.name()?;
            self.take("[]");
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn columns(text: &str) -> Vec<String> {
        read(text).expect("it is in the grammar").columns
    }

    fn reached(text: &str) -> Reached {
        let mut tables = read(text).expect("it is in the grammar").tables;
        assert_eq!(tables.len(), 1, "{text}");
        tables.remove(0)
    }

    #[test]
    fn plain_columns_in_every_way_of_writing_them() {
        assert_eq!(columns("id, name"), ["id", "name"]);
        assert_eq!(columns("\n  id,\n  due_on\n"), ["id", "due_on"]);
        assert_eq!(columns("\"First Name\", id"), ["First Name", "id"]);
        assert!(read("").unwrap().columns.is_empty());
        let all = read("*, id").unwrap();
        assert!(all.every);
        assert_eq!(all.columns, ["id"]);
    }

    #[test]
    fn an_alias_a_cast_a_path_and_a_sum_name_the_real_column() {
        assert_eq!(columns("total:amount"), ["amount"]);
        assert_eq!(columns("amount::text"), ["amount"]);
        assert_eq!(columns("total:amount::text, id"), ["amount", "id"]);
        assert_eq!(columns("meta->>tier"), ["meta"]);
        assert_eq!(columns("tier:meta->plan->>tier"), ["meta"]);
        assert_eq!(columns("first:tags->0"), ["tags"]);
        assert_eq!(columns("amount.sum()"), ["amount"]);
        assert_eq!(columns("all:amount.sum()::int, id"), ["amount", "id"]);
    }

    #[test]
    fn a_count_is_no_column() {
        assert!(columns("count").is_empty());
        assert!(columns("count()").is_empty());
        assert!(columns("n:count()").is_empty());
        let lines = reached("lines(count)");
        assert_eq!(
            (lines.name.as_str(), lines.selected.columns.len()),
            ("lines", 0)
        );
    }

    #[test]
    fn a_table_with_an_alias_a_hint_and_tables_of_its_own() {
        let one =
            reached("customer:customers!orders_customer_fkey!inner(name, city:cities(title))");
        assert_eq!(one.alias.as_deref(), Some("customer"));
        assert_eq!(one.name, "customers");
        assert_eq!(one.selected.columns, ["name"]);
        assert_eq!(one.selected.tables[0].name, "cities");
        assert_eq!(one.selected.tables[0].selected.columns, ["title"]);
        assert_eq!(reached("...customers(name)").name, "customers");
        assert!(reached("customers(*)").selected.every);
    }

    #[test]
    fn a_text_outside_the_grammar_is_not_read() {
        for text in [
            "id name(",
            "id)",
            "customers(name",
            "id, , name",
            "a+b",
            "amount.sum",
            "a!b",
            "\"a",
            "id;",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
        assert_eq!(read(&"a(".repeat(5000)), None);
    }
}
