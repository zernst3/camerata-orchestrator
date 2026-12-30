//! Types between a tag and its text: `` sql<{ id: number }[]>`...` ``. The grammar takes some of
//! them for damage, and no reader needs them.

/// The text with blanks for each such type, so that every place stays. `None` when it has none.
pub(super) fn without_tag_types(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut whole = bytes.to_vec();
    for (at, _) in text.match_indices(">`") {
        if let Some(start) = opens(&bytes[..=at]) {
            for byte in &mut whole[start..=at] {
                if *byte != b'\n' {
                    *byte = b' ';
                }
            }
        }
    }
    if whole == bytes {
        return None;
    }
    String::from_utf8(whole).ok()
}

/// Where the `<` stands that the last `>` closes, when a name stands right before it.
fn opens(until: &[u8]) -> Option<usize> {
    const MOST: usize = 4000;
    let mut depth = 0usize;
    for at in (0..until.len()).rev().take(MOST) {
        match until[at] {
            b'>' if at > 0 && until[at - 1] == b'=' => {}
            b'>' => depth += 1,
            b'<' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    let before = *until.get(at.checked_sub(1)?)?;
                    let is_name = before.is_ascii_alphanumeric() || matches!(before, b'_' | b'$');
                    return (is_name && until[at + 1] != b'/').then_some(at);
                }
            }
            b'`' => return None,
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::without_tag_types;

    #[test]
    fn a_type_before_a_text_goes_and_every_place_stays() {
        let text = "db.$queryRaw<{ a: Map<string, () => void>;\n b: \"é\" }[]>`select 1`";
        let whole = without_tag_types(text).expect("a type");
        assert_eq!(whole.len(), text.len());
        assert_eq!(whole.lines().count(), 2);
        assert!(whole.starts_with("db.$queryRaw   ") && whole.ends_with(" `select 1`"));
    }

    #[test]
    fn what_is_no_type_stays() {
        for text in ["const a = `<b>x</b>`;", "a > `x`", "const a = b<c>(d)"] {
            assert_eq!(without_tag_types(text), None, "{text}");
        }
    }
}
