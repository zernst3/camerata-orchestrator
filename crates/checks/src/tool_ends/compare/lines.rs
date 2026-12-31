//! What the operator reads about a difference.

use super::*;

/// One difference in a sentence for the reader.
fn sentence(difference: &Difference) -> String {
    let (tool, described) = (&difference.tool, spot(&difference.described));
    let run = spot(&difference.run);
    match &difference.kind {
        Kind::NothingRuns {
            run_instead,
            others,
        } => {
            let instead = run_instead.as_ref().map_or(String::new(), |name| {
                format!(", and `{name}`, which is not described")
            });
            let others = match others {
                1 => "another tool".to_string(),
                count => format!("{count} other tools"),
            };
            format!("`{tool}` is described in {described} and nothing runs it. {run} runs {others} of its list{instead}.")
        }
        Kind::FieldNotDescribed {
            field,
            has_default,
            described_instead,
        } => {
            let needs = if *has_default { "reads" } else { "needs" };
            let instead = described_instead.as_ref().map_or(String::new(), |name| {
                format!(", but `{name}`, which the code does not read")
            });
            format!("`{tool}` {needs} `{field}` in {run}. Its description in {described} has no such field{instead}.")
        }
        Kind::PageWaitsFor { name } => format!(
            "`{tool}` is described in {described} and holds no code, and no page answers it by its name. {run} waits for `{name}`, which the model does not get."
        ),
        Kind::MayBeMissing { field } => format!(
            "`{tool}` uses `{field}` in {run} as if it were always there. Its description in {described} lets the model leave it out."
        ),
        Kind::OtherKind { field, told, does } => format!(
            "`{tool}` calls `{does}` on `{field}` in {run}. Its description in {described} makes `{field}` {told}, which has no `{does}`."
        ),
        Kind::KindRefused { field, told, takes } => format!(
            "`{tool}` checks in {run} that `{field}` is {takes}. Its description in {described} makes `{field}` {told}, so the call is refused."
        ),
        Kind::RefusedWithout { field } => format!(
            "`{tool}` refuses the call in {run} when `{field}` is missing. Its description in {described} lets the model leave it out."
        ),
        Kind::ValueRefused {
            field,
            value,
            allowed,
        } => format!(
            "`{tool}` checks `{field}` in {run} and only takes {}. Its description in {described} also allows `{value}`, which is refused.",
            listed(allowed)
        ),
        Kind::NoSuchValue {
            field,
            value,
            allowed,
        } => format!(
            "`{tool}` waits for `{value}` in `{field}` in {run}. Its description in {described} only allows {}.",
            listed(allowed)
        ),
        Kind::NoSuchTool { instead } => {
            let instead = instead
                .as_ref()
                .map_or(String::new(), |name| format!(", but `{name}`"));
            format!("The code asks for a tool `{tool}` in {run}. The model gets no tool of that name in {described}{instead}.")
        }
    }
}

impl Compared {
    /// The tools of which only the written description was compared.
    fn said_as_written(&self) -> Option<String> {
        let first = self.as_written.iter().min_by_key(|unsure| &unsure.place)?;
        let (count, them) = match self.as_written.len() {
            1 => ("1 tool was".to_string(), "its description"),
            count => (format!("{count} tools were"), "their descriptions"),
        };
        Some(format!(
            "{count} compared with {them} as written, because what the code does with {them} later is not followed, first in {}.",
            spot(&first.place)
        ))
    }

    /// The result for the operator, one line each: what is certain, what a person decides, what
    /// can't be told and what was not read.
    pub fn lines(&self) -> Vec<String> {
        let held = self.held.iter().map(|d| {
            let why = match d.kind {
                Kind::RefusedWithout { .. } => "",
                _ => " The two names differ only in spelling.",
            };
            format!("For a person to decide: {}{why}", sentence(d))
        });
        let doubts = self.not_compared.iter().chain(&self.unread);
        let likely = doubts.filter(|n| n.is_likely);
        let likely = likely.map(|n| {
            format!(
                "Likely a fault, for a person to check: `{}` ({}): {}.",
                n.tool,
                spot(&n.place),
                n.reason
            )
        });
        let unread = self.unread.iter().filter(|n| !n.is_likely).map(|n| {
            format!(
                "Worth knowing about `{}` ({}): {}.",
                n.tool,
                spot(&n.place),
                n.reason
            )
        });
        let open = self.not_compared.iter().filter(|n| !n.is_likely).map(|n| {
            format!(
                "Can't tell whether both ends of `{}` ({}) say the same: {}.",
                n.tool,
                spot(&n.place),
                n.reason
            )
        });
        let not_read = self
            .not_read
            .iter()
            .map(|u| format!("Not read: {}, in {}.", u.reason, spot(&u.place)));
        self.differences
            .iter()
            .map(sentence)
            .chain(held)
            .chain(likely)
            .chain(unread)
            .chain(open)
            .chain(not_read)
            .chain(self.said_as_written())
            .collect()
    }
}
