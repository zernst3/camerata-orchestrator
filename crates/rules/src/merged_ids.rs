//! The ids of rules that were merged into another rule, and the id each one goes by now.
//!
//! One fault is reported by one rule, so rules that looked for the same fault were merged
//! (December 2026). Their old ids still stand in saved projects and inspections, in decisions, in
//! `camerata:allow` comments in a client's code and in committed baselines. Whatever reads an id
//! from there goes through [`current_id`], so nothing that was decided under an old id is lost.
//!
//! An old id is never given to a new rule.

/// `(old id, id of the rule that covers it now)`, sorted by the old id.
pub const MERGED: &[(&str, &str)] = &[
    ("ARCH-EXPLICIT-TX-1", "ARCH-MULTI-WRITE-ATOMIC-1"),
    ("ARCH-HANDLER-NO-DB-1", "ARCH-STRICT-LAYERING-1"),
    (
        "ARCH-SERVER-CLIENT-PROJECTION-1",
        "ARCH-RESPONSE-FIELD-PROJECTION-1",
    ),
    ("INTEGRATION-API-CONTRACT-1", "ARCH-APP-SERVER-AGREE-1"),
    ("INTEGRATION-AUTH-SEAM-1", "ARCH-SERVER-AUTHZ-1"),
    ("INTEGRATION-EVENT-WIRING-1", "ARCH-MESSAGE-BOTH-ENDS-1"),
    (
        "JAVASCRIPT-EXPRESS-THIN-CONTROLLERS-1",
        "ARCH-WORKFLOW-ONE-PATH-1",
    ),
    (
        "JAVASCRIPT-EXPRESS-VALIDATE-INPUT-1",
        "ARCH-BOUNDARY-VALIDATION-1",
    ),
    (
        "JAVASCRIPT-NEST-THIN-CONTROLLERS-DELEGATE-1",
        "ARCH-WORKFLOW-ONE-PATH-1",
    ),
    ("JAVASCRIPT-REACT-KEYED-LISTS-1", "UI-STABLE-LIST-KEYS-1"),
    (
        "JAVASCRIPT-TESTING-AAA-STRUCTURE-1",
        "TESTING-ARRANGE-ACT-ASSERT-1",
    ),
    (
        "JAVASCRIPT-TESTING-DETERMINISTIC-1",
        "TESTING-DETERMINISTIC-1",
    ),
    ("JAVASCRIPT-TESTING-NAMING-1", "TESTING-AS-DOCUMENTATION-1"),
    (
        "PYTHON-DJANGO-FAT-MODEL-SERVICE-1",
        "ARCH-WORKFLOW-ONE-PATH-1",
    ),
    (
        "PYTHON-DJANGO-FORMS-SERIALIZERS-VALIDATE-1",
        "ARCH-BOUNDARY-VALIDATION-1",
    ),
    (
        "PYTHON-DJANGO-ORM-PARAMETERIZED-1",
        "SEC-NO-RAW-SQL-CONCAT-1",
    ),
    ("PYTHON-DJANGO-SELECT-RELATED-1", "SQL-DB-NPLUSONE-1"),
    (
        "PYTHON-DJANGO-SETTINGS-FROM-ENV-1",
        "SEC-NO-HARDCODED-SECRETS-1",
    ),
    (
        "PYTHON-FLASK-CONFIG-FROM-ENV-1",
        "SEC-NO-HARDCODED-SECRETS-1",
    ),
    (
        "PYTHON-FLASK-PARAMETERIZED-SQL-1",
        "SEC-NO-RAW-SQL-CONCAT-1",
    ),
    (
        "PYTHON-FLASK-REQUEST-VALIDATION-1",
        "ARCH-BOUNDARY-VALIDATION-1",
    ),
    ("PYTHON-FLASK-SERVICE-LAYER-1", "ARCH-WORKFLOW-ONE-PATH-1"),
    ("PYTHON-ORM-EAGER-LOAD-1", "SQL-DB-NPLUSONE-1"),
    ("PYTHON-PARAMETERIZED-SQL-1", "SEC-NO-RAW-SQL-CONCAT-1"),
    ("PYTHON-SERVICE-LAYER-1", "ARCH-WORKFLOW-ONE-PATH-1"),
    ("PYTHON-SETTINGS-FROM-ENV-1", "SEC-NO-HARDCODED-SECRETS-1"),
    (
        "PYTHON-TESTING-AAA-STRUCTURE-1",
        "TESTING-ARRANGE-ACT-ASSERT-1",
    ),
    ("PYTHON-TESTING-NO-FLAKY-1", "TESTING-DETERMINISTIC-1"),
    ("SQL-MONEY-FLOAT-1", "ARCH-EXACT-DECIMALS-1"),
    (
        "SUPABASE-AUTH-REDIRECT-ALLOWLIST-1",
        "SEC-SIGNIN-RETURN-ADDRESS-EXACT-1",
    ),
    (
        "SUPABASE-RLS-DISABLED-NOT-RESTORED-1",
        "SUPABASE-RLS-ENABLED-1",
    ),
    ("SUPABASE-RLS-POLICY-DISABLED-1", "SUPABASE-RLS-ENABLED-1"),
    (
        "TESTING-ONE-ASSERTION-PER-TEST-1",
        "TESTING-ARRANGE-ACT-ASSERT-1",
    ),
];

/// The id `id` goes by now: the rule it was merged into, or `id` itself.
pub fn current_id(id: &str) -> &str {
    match MERGED.binary_search_by(|(old, _)| (*old).cmp(id)) {
        Ok(i) => MERGED[i].1,
        Err(_) => id,
    }
}

/// Whether two ids name the same rule today.
pub fn same_rule(a: &str, b: &str) -> bool {
    current_id(a) == current_id(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_sorted_and_no_old_id_leads_to_another_old_id() {
        assert!(
            MERGED.windows(2).all(|w| w[0].0 < w[1].0),
            "sorted, no id twice"
        );
        for (old, new) in MERGED {
            assert_eq!(current_id(old), *new);
            assert_eq!(
                current_id(new),
                *new,
                "{old} leads to {new}, which is merged itself"
            );
        }
    }

    #[tokio::test]
    async fn every_merged_rule_is_gone_and_its_id_finds_the_rule_that_covers_it() {
        let set = crate::load_corpus(std::path::Path::new(crate::DEFAULT_CORPUS_PATH))
            .await
            .expect("corpus loads");
        assert_eq!(MERGED.len(), 33);
        for (old, new) in MERGED {
            assert!(
                !set.iter().any(|r| r.id_str() == *old),
                "{old} is merged and must be gone"
            );
            let found = set
                .get_by_id(old)
                .unwrap_or_else(|| panic!("{old} must lead to {new}"));
            assert_eq!(found.id_str(), *new);
        }
    }

    #[test]
    fn an_id_that_was_never_merged_stays_as_it_is() {
        assert_eq!(
            current_id("ARCH-BOUNDARY-VALIDATION-1"),
            "ARCH-BOUNDARY-VALIDATION-1"
        );
        assert_eq!(current_id("CLIENT-OWN-RULE-1"), "CLIENT-OWN-RULE-1");
        assert!(!same_rule(
            "ARCH-BOUNDARY-VALIDATION-1",
            "CLIENT-OWN-RULE-1"
        ));
    }
}
