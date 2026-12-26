//! Reading the judge's reply: find the one object of the form asked for, then each answer by
//! itself, so one answer that cannot be read is that item's slip and not the whole reply's.

use serde::de::IgnoredAny;
use serde::Deserialize;

/// The object asked for. A key given twice is not this form.
#[derive(Deserialize)]
struct Reply {
    items: Vec<Entry>,
}

/// One entry of `items`, as far as it can be read. Untagged, so an entry in another form (a key
/// given twice, a list where the rule belongs) is read for its number alone.
#[derive(Deserialize)]
#[serde(untagged)]
enum Entry {
    InForm {
        n: usize,
        #[serde(default)]
        rule: Option<String>,
        #[serde(default)]
        reason: String,
    },
    NumberOnly {
        n: usize,
    },
    Unread(IgnoredAny),
}

/// The answer the reply gives to item `n`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Answer {
    pub n: usize,
    /// What it says; `None` when the entry is not in the form asked for.
    pub said: Option<Said>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Said {
    /// The rule named, or `None` for "no listed rule fits".
    pub rule: Option<String>,
    pub reason: String,
}

/// The answers in `text`, in the order given. The reply must hold exactly one whole object of the
/// form asked for; other text and objects of another form around it do not matter. `Err` says why
/// it was not read: none, or more than one, and then none of them is chosen.
pub(super) fn read(text: &str) -> Result<Vec<Answer>, String> {
    let mut found = whole_objects(text).filter_map(|json| serde_json::from_str::<Reply>(json).ok());
    let Some(reply) = found.next() else {
        return Err(why_none(text));
    };
    let more = found.count();
    if more > 0 {
        return Err(format!(
            "the reply holds {} objects of the form asked for, and only one is wanted",
            more + 1
        ));
    }
    Ok(reply
        .items
        .into_iter()
        .filter_map(|entry| match entry {
            Entry::InForm { n, rule, reason } => {
                let rule = rule
                    .map(|r| r.trim().to_string())
                    .filter(|r| !r.is_empty() && !r.eq_ignore_ascii_case("null"));
                Some(Answer {
                    n,
                    said: Some(Said { rule, reason }),
                })
            }
            Entry::NumberOnly { n } => Some(Answer { n, said: None }),
            Entry::Unread(_) => None,
        })
        .collect())
}

/// Every whole JSON object of `text` that does not stand inside another whole one.
fn whole_objects(text: &str) -> impl Iterator<Item = &str> {
    let mut at = 0;
    std::iter::from_fn(move || loop {
        let start = at + text[at..].find('{')?;
        let mut values =
            serde_json::Deserializer::from_str(&text[start..]).into_iter::<IgnoredAny>();
        if matches!(values.next(), Some(Ok(_))) {
            at = start + values.byte_offset();
            return Some(&text[start..at]);
        }
        at = start + 1;
    })
}

/// Why no object of the form asked for was found.
fn why_none(text: &str) -> String {
    let Some(json) = crate::ai_audit::extract_json_object(text) else {
        return "the reply holds no JSON object".to_string();
    };
    match serde_json::from_str::<Reply>(json) {
        Err(e) => format!("the reply is not the object asked for: {e}"),
        Ok(_) => "the reply is not the object asked for".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: &str = r#"{"items": [{"n": 1, "rule": "ARCH-A-1", "reason": "x"}]}"#;

    fn said(n: usize, rule: Option<&str>) -> Answer {
        Answer {
            n,
            said: Some(Said {
                rule: rule.map(str::to_string),
                reason: "x".to_string(),
            }),
        }
    }

    #[test]
    fn the_one_object_is_read_whatever_stands_around_it() {
        for text in [
            ONE.to_string(),
            format!("```json\n{ONE}\n```"),
            format!("As {{asked}}: {ONE}"),
            format!("{ONE}\n\n}}"),
            format!("{ONE}\n{{\"note\": {{\"n\": 2}}}}"),
            format!("{{\"items\": \"see below\"}} {ONE}"),
            format!("{ONE} {{\"items\": [{{\"n\": 1,"),
        ] {
            assert_eq!(read(&text), Ok(vec![said(1, Some("ARCH-A-1"))]), "{text}");
        }
    }

    #[test]
    fn none_and_more_than_one_are_refused_with_the_reason() {
        let why = |text: &str| read(text).unwrap_err();
        assert_eq!(why("I cannot."), "the reply holds no JSON object");
        assert!(why(r#"{"answers": []}"#).starts_with("the reply is not the object asked for: "));
        assert!(why(r#"{"items": [{"n": 1, "#).contains("no JSON object"));
        // The same object twice is two objects too: which one is meant is not for us to say.
        assert_eq!(
            why(&format!("{ONE}\n{ONE}")),
            "the reply holds 2 objects of the form asked for, and only one is wanted"
        );
        // Two lists in one object are not one answer.
        assert!(why(r#"{"items": [], "items": []}"#).contains("duplicate field"));
        // An object that holds the one asked for is another form.
        assert!(why(&format!("{{\"draft\": {ONE}}}")).contains("not the object asked for"));
    }

    #[test]
    fn each_answer_is_read_by_itself() {
        let text = r#"{"items": [
            {"n": 1, "rule": " ARCH-A-1 ", "reason": "x", "sure": true},
            {"n": 2, "rule": null, "reason": "x"},
            {"n": 3, "rule": "NULL", "reason": "x"},
            {"n": 4, "rule": ["ARCH-A-1"], "reason": "x"},
            {"n": 5, "rule": "ARCH-A-1", "rule": "ARCH-B-1", "reason": "x"},
            {"rule": "ARCH-A-1", "reason": "x"},
            "7"
        ]}"#;
        let unread = |n| Answer { n, said: None };
        assert_eq!(
            read(text),
            Ok(vec![
                said(1, Some("ARCH-A-1")),
                said(2, None),
                said(3, None),
                unread(4),
                unread(5),
            ])
        );
    }
}
