//! The look-up of a fix that is named in a text (#1715).

use super::*;

/// The fixes are looked up in a sorted list, and the answer is the one of holding a text against
/// every row, for many made-up fixes that share their beginnings.
#[test]
fn a_look_up_among_the_fixes_is_a_look_at_every_row() {
    // A fixed stream of numbers, so a failure is the same one every time.
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = |below: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % below
    };
    let mut made_up = |most: u64| -> String {
        let parts = ["a", "b", "\u{e9}", ": ", "ab"];
        (0..next(most))
            .map(|_| parts[next(parts.len() as u64) as usize])
            .collect()
    };
    let (mut alike, mut held) = (0, 0);
    for round in 0..400 {
        let rows: Vec<Value> = (0..round % 7)
            .map(|_| serde_json::json!({ "fix": made_up(6) }))
            .collect();
        let fixes = Fixes::of(&rows);
        for _ in 0..40 {
            let said = made_up(8);
            let each = |holds: &dyn Fn(&str) -> bool| rows.iter().any(|r| holds(&fix_of(r)));
            let one_alike = each(&|fix| !fix.is_empty() && starts_alike(fix, &said));
            let one_holds = each(&|fix| {
                fix.starts_with(&said) || after_a_name(fix).any(|part| part.starts_with(&said))
            });
            assert_eq!(fixes.any_alike(&said), one_alike, "{said:?} among {rows:?}");
            assert_eq!(fixes.any_holds(&said), one_holds, "{said:?} among {rows:?}");
            alike += usize::from(one_alike);
            held += usize::from(one_holds);
        }
    }
    assert!((1_000..15_000).contains(&alike), "{alike} of 16000 alike");
    assert!((1_000..15_000).contains(&held), "{held} of 16000 held");
}
