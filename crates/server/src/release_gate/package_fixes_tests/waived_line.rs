//! A waiver comment on the line of another problem. The waived row is no part of the merge of the
//! rows at one place, so the gate does not ask it to name a head, whatever the reviewer decided. A
//! merge is a decision too.

use super::*;

#[test]
fn a_waived_row_beside_an_open_problem_does_not_stop_the_package() {
    let mut waived = row("SYN-A-1", "src/a.ts", 5, "high", "The total is wrong");
    waived.status = crate::finding_status::WAIVED_INLINE.to_string();
    let open = row("SYN-B-1", "src/a.ts", 5, "high", "The input is not checked");
    let report = report_of(vec![waived, open]);
    for ruling in ["Confirmed", "Ignored", "TechDebt", "FalsePositive"] {
        let on_the_waived = decided(
            &report,
            |f| f.rule_id == "SYN-A-1",
            &wire(ruling, "read it in person"),
        );
        let (entries, json) = written(report.clone(), &on_the_waived);
        let problems = counts_problems(&entries, &json);
        assert!(problems.is_empty(), "{ruling}: {}", messages(&problems));
    }
}
