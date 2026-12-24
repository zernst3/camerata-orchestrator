//! The answer of a reviewer, as text and as what it says about each tool.

/// A line of a file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Line {
    pub file: String,
    pub line: u32,
}

/// A field with its line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    /// The model must give it, or the code can't do without it.
    pub needed: bool,
    pub at: Line,
}

/// A field that gets another name on its way from the model to the code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversion {
    /// As the model gives it.
    pub from: String,
    /// As the code gets it.
    pub to: String,
    pub at: Line,
}

/// Who runs a tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Runs {
    /// `picked` and `called` are the two lines that show it. The names of `reads` are those that
    /// stand in the code.
    Code {
        picked: Line,
        called: Line,
        converted: Vec<Conversion>,
        reads: Vec<Field>,
    },
    Nothing,
    /// It can't be told, or the block does not keep to the form.
    NotSaid(String),
}

/// The block for one tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub tool: String,
    /// The name the model sees, with its line.
    pub sent_as: Option<(String, Line)>,
    pub told: Vec<Field>,
    pub runs: Runs,
}

/// Every block of an answer. Text around the blocks is left out.
pub fn parse(text: &str) -> Vec<Answer> {
    let mut blocks: Vec<(String, Vec<&str>)> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix("TOOL ") {
            blocks.push((plain(name), Vec::new()));
        } else if let Some((_, lines)) = blocks.last_mut().filter(|_| !line.is_empty()) {
            lines.push(line);
        }
    }
    let answers = blocks.into_iter();
    answers.map(|(tool, lines)| block(tool, &lines)).collect()
}

fn block(tool: String, lines: &[&str]) -> Answer {
    let mut sent_as = None;
    let (mut told, mut reads, mut converted) = (Vec::new(), Vec::new(), Vec::new());
    let mut says_converted = false;
    let (mut picked, mut called, mut other) = (None, None, None);
    let mut broken = None;
    for line in lines {
        let is_read = if let Some(rest) = line.strip_prefix("SENT AS ") {
            sent_as = place(rest).map(|(name, at)| (plain(name), at));
            sent_as.is_some()
        } else if let Some(rest) = line.strip_prefix("TOLD ") {
            field(rest).map(|field| told.push(field)).is_some()
        } else if let Some(rest) = line.strip_prefix("READS ") {
            field(rest).map(|field| reads.push(field)).is_some()
        } else if let Some(rest) = line.strip_prefix("CONVERTED ") {
            says_converted = true;
            conversion(rest).map(|c| converted.push(c)).is_some()
        } else if line.starts_with("NOT CONVERTED") {
            says_converted = true;
            true
        } else if let Some(rest) = line.strip_prefix("PICKED ") {
            picked = place(rest).map(|(_, at)| at);
            picked.is_some()
        } else if let Some(rest) = line.strip_prefix("CALLED ") {
            called = place(rest).map(|(_, at)| at);
            called.is_some()
        } else if line.starts_with("NOTHING RUNS IT") {
            other = Some(Runs::Nothing);
            true
        } else if line.starts_with("CAN'T TELL") {
            other = Some(Runs::NotSaid((*line).to_string()));
            true
        } else {
            // Words of its own beside the form.
            true
        };
        if !is_read {
            broken.get_or_insert_with(|| format!("a line that does not keep to the form: {line}"));
        }
    }
    let runs = match (broken, other, picked, called) {
        (Some(broken), ..) => Runs::NotSaid(broken),
        (_, Some(other), None, None) => other,
        (_, None, Some(_), Some(_)) if !says_converted => {
            Runs::NotSaid("whether names are converted is not said".to_string())
        }
        (_, None, Some(picked), Some(called)) => Runs::Code {
            picked,
            called,
            converted,
            reads,
        },
        _ => Runs::NotSaid("the two lines are not both given".to_string()),
    };
    Answer {
        tool,
        sent_as,
        told,
        runs,
    }
}

/// `<words> AT <file>:<line>`.
fn place(text: &str) -> Option<(&str, Line)> {
    let (words, at) = match text.strip_prefix("AT ") {
        Some(at) => ("", at),
        None => text.rsplit_once(" AT ")?,
    };
    let (file, line) = at.trim().trim_matches('`').rsplit_once(':')?;
    let line = Line {
        file: file.trim_start_matches("./").to_string(),
        line: line.parse().ok()?,
    };
    Some((words.trim(), line))
}

/// `AT <file>:<line> FROM <name> TO <name>`.
fn conversion(text: &str) -> Option<Conversion> {
    let (at, names) = text.split_once(" FROM ")?;
    let (from, to) = names.split_once(" TO ")?;
    let (_, at) = place(at)?;
    Some(Conversion {
        from: plain(from),
        to: plain(to),
        at,
    })
}

fn field(text: &str) -> Option<Field> {
    let (words, at) = place(text)?;
    let (name, need) = words.rsplit_once(' ')?;
    let needed = match need {
        "required" | "needed" => true,
        "optional" => false,
        _ => return None,
    };
    Some(Field {
        name: plain(name),
        needed,
        at,
    })
}

fn plain(name: &str) -> String {
    name.trim().trim_matches(['`', '"', '\'']).to_string()
}
