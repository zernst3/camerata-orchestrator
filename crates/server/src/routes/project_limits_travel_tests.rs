//! #877: one rule for every Run limits row in a project export. Export a project with every row
//! away from its default, import the file into a fresh console and read Settings back: each
//! travelling row shows the exported value, each staying row shows its default. An out-of-range
//! travelling row refuses the import with the field, the value and the range.

use camerata_api_types::limits::{Travel, SETTINGS_PLACE};

use super::*;

/// A value away from the default and inside the bounds, different for each row.
fn non_default(key: LimitKey) -> u64 {
    let spec = key.spec();
    match spec.default {
        Some(d) if d < spec.max => d + 1,
        Some(d) => d - 1,
        None => 11,
    }
}

/// A save with every run limit away from its default.
fn save_every_row_away_from_its_default() -> Value {
    let mut req = SaveLimitsReq::defaults();
    for key in LimitKey::ALL {
        req.run.insert(key, Some(non_default(key)));
    }
    serde_json::to_value(req).unwrap()
}

async fn export(app: &axum::Router, id: &str) -> Value {
    let (status, doc) = call(app, "GET", &format!("/api/projects/{id}/export"), None).await;
    assert_eq!(status, StatusCode::OK, "{doc}");
    doc
}

#[tokio::test]
async fn an_export_and_import_round_trip_carries_every_travelling_row_and_no_staying_row() {
    let (_state, app, id) = app_with_project();
    let (status, saved) = call(
        &app,
        "POST",
        &format!("/api/projects/{id}/limits"),
        Some(save_every_row_away_from_its_default()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    for key in LimitKey::ALL {
        assert_eq!(
            row(&saved, key.id())["value"],
            non_default(key),
            "{} is saved before the export",
            key.id()
        );
    }

    let doc = export(&app, &id).await;
    // The staying rows are not in the file at all.
    for key in LimitKey::ALL {
        if key.travel() == Travel::StaysOnMachine {
            assert!(
                doc["limits"]["run"].get(key.id()).is_none(),
                "{} is not exported: {doc}",
                key.id()
            );
        }
    }
    assert_eq!(
        doc["dev_run_spend_limit_cents"],
        Value::Null,
        "the per-unit budget is not exported"
    );

    // A fresh console (a fresh data folder) imports the file.
    let fresh_state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let fresh = router(fresh_state.clone());
    let (status, imported) = call(&fresh, "POST", "/api/projects/import", Some(doc)).await;
    assert_eq!(status, StatusCode::OK, "{imported}");
    assert_eq!(imported["ok"], true, "{imported}");
    let new_id = imported["project"]["id"].as_str().unwrap().to_string();
    let (_, view) = call(
        &fresh,
        "GET",
        &format!("/api/projects/{new_id}/limits"),
        None,
    )
    .await;
    assert_eq!(view["refused"], Value::Null, "{view}");
    for key in LimitKey::ALL {
        let expected = match key.travel() {
            Travel::WithProject => json!(non_default(key)),
            Travel::StaysOnMachine => json!(key.spec().default),
        };
        assert_eq!(
            row(&view, key.id())["value"],
            expected,
            "{} after the round trip",
            key.id()
        );
    }
    assert_eq!(
        fresh_state
            .projects
            .get(&new_id)
            .unwrap()
            .dev_run_spend_limit_cents,
        None
    );

    // The import says which limits it brought in: every travelling row, by name.
    let brought: Vec<&str> = imported["limits"]["brought_in"]
        .as_array()
        .unwrap_or_else(|| panic!("no limits summary: {imported}"))
        .iter()
        .map(|b| b["label"].as_str().unwrap())
        .collect();
    let travelling: Vec<&str> = LimitKey::ALL
        .into_iter()
        .filter(|k| k.travel() == Travel::WithProject)
        .map(|k| k.spec().label)
        .collect();
    assert_eq!(brought, travelling);
    assert_eq!(imported["limits"]["left_out"], json!([]));
}

/// An export made before #877 carries the budgets. The import reads none of them and says so.
#[tokio::test]
async fn an_older_export_that_carries_the_budgets_brings_none_of_them_in() {
    let (state, app, _) = app_with_project();
    let doc = json!({
        "name": "Acme older export",
        "max_iterations": 3,
        "dev_run_spend_limit_cents": 5000,
        "limits": { "run": {
            "agents_at_once": 2,
            "engagement_budget_dollars": 900,
            "per_unit_budget_dollars": 50,
            "scheduled_inspection_spend_dollars": 25
        } }
    });
    let (_, imported) = call(&app, "POST", "/api/projects/import", Some(doc)).await;
    assert_eq!(imported["ok"], true, "{imported}");
    let new_id = imported["project"]["id"].as_str().unwrap().to_string();
    let project = state.projects.get(&new_id).unwrap();
    assert_eq!(project.dev_run_spend_limit_cents, None);
    let limits = project.limits().unwrap();
    assert_eq!(limits.agents_at_once(), 2);
    assert_eq!(limits.loop_guard(), 3);
    for key in [
        LimitKey::EngagementBudgetDollars,
        LimitKey::PerUnitBudgetDollars,
        LimitKey::ScheduledInspectionSpendDollars,
    ] {
        assert_eq!(limits.get(key), None, "{} stays unset", key.id());
    }
    assert_eq!(
        imported["limits"]["left_out"],
        json!([
            "Engagement budget",
            "Per-unit budget",
            "Scheduled inspection spend limit"
        ])
    );
}

/// An overwrite keeps this machine's budgets and takes the file's travelling rows.
#[tokio::test]
async fn an_overwrite_keeps_this_machines_budgets() {
    let (state, app, id) = app_with_project();
    let mut req = SaveLimitsReq::defaults();
    req.run.insert(LimitKey::PerUnitBudgetDollars, Some(40));
    req.run.insert(LimitKey::EngagementBudgetDollars, Some(400));
    req.run.insert(LimitKey::AgentsAtOnce, Some(5));
    let (status, saved) = call(
        &app,
        "POST",
        &format!("/api/projects/{id}/limits"),
        Some(serde_json::to_value(req).unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");

    let doc = json!({
        "name": "Acme",
        "overwrite": true,
        "max_iterations": 2,
        "dev_run_spend_limit_cents": 9900,
        "limits": { "run": { "agents_at_once": 2, "engagement_budget_dollars": 1 } }
    });
    let (_, imported) = call(&app, "POST", "/api/projects/import", Some(doc)).await;
    assert_eq!(imported["overwritten"], true, "{imported}");
    let limits = state.projects.get(&id).unwrap().limits().unwrap();
    assert_eq!(limits.agents_at_once(), 2, "the file's travelling row");
    assert_eq!(limits.loop_guard(), 2);
    assert_eq!(limits.per_unit_budget_dollars(), Some(40), "this machine's");
    assert_eq!(
        limits.get(LimitKey::EngagementBudgetDollars),
        Some(400),
        "this machine's"
    );
}

/// Every travelling row past its bounds refuses the import with the field, the value and the
/// range. Nothing is created, and an overwrite leaves the project as it was.
#[tokio::test]
async fn any_travelling_row_out_of_range_refuses_the_import_by_field_value_and_range() {
    let (state, app, id) = app_with_project();
    let before = state.projects.list().len();
    for key in LimitKey::ALL {
        if key.travel() != Travel::WithProject || key == LimitKey::LoopGuard {
            continue;
        }
        let spec = key.spec();
        let bad = spec.max + 1;
        for overwrite in [false, true] {
            let doc = json!({
                "name": if overwrite { "Acme" } else { "Rejected" },
                "overwrite": overwrite,
                "limits": { "run": { key.id(): bad } }
            });
            let (_, refused) = call(&app, "POST", "/api/projects/import", Some(doc)).await;
            assert_eq!(refused["ok"], false, "{refused}");
            assert_eq!(
                refused["message"],
                format!(
                    "The {} in this import is {bad}, which is outside {} to {}. Nothing was \
                     imported. Fix the value in the file and import again.",
                    spec.label, spec.min, spec.max
                ),
            );
        }
    }
    assert_eq!(state.projects.list().len(), before, "nothing was created");
    assert!(
        state.projects.get(&id).unwrap().limits.run.is_empty(),
        "the overwrite target is untouched"
    );
    // The refusal does not point at Settings: the fix is in the file.
    let (_, refused) = call(
        &app,
        "POST",
        "/api/projects/import",
        Some(json!({ "name": "Rejected", "limits": { "run": { "agents_at_once": 40 } } })),
    )
    .await;
    assert!(
        !refused["message"]
            .as_str()
            .unwrap()
            .contains(SETTINGS_PLACE),
        "{refused}"
    );
}

/// An overwrite resets every travelling row the file does not carry. The summary names each row
/// whose value changed on this machine, a row sent back to its default included, so a tightened
/// cap that goes back to its default is never hidden behind "No limits brought in".
#[tokio::test]
async fn an_overwrite_names_every_limit_it_changed_even_one_sent_back_to_its_default() {
    let (_state, app, id) = app_with_project();
    let mut req = SaveLimitsReq::defaults();
    req.run.insert(LimitKey::AgentsAtOnce, Some(5));
    let (status, saved) = call(
        &app,
        "POST",
        &format!("/api/projects/{id}/limits"),
        Some(serde_json::to_value(req).unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");

    let doc = json!({ "name": "Acme", "overwrite": true });
    let (_, imported) = call(&app, "POST", "/api/projects/import", Some(doc)).await;
    assert_eq!(imported["overwritten"], true, "{imported}");
    let summary: camerata_api_types::limits::ImportedLimits =
        serde_json::from_value(imported["limits"].clone()).unwrap();
    let summary = summary.summary();
    assert!(
        summary.contains("Agents at once 3 runs (was 5)"),
        "the reset row is named with its old and new value: {summary}"
    );
    assert!(
        !summary.contains("No limits brought in"),
        "the summary does not say nothing changed: {summary}"
    );

    // The same file again changes nothing, and says so.
    let doc = json!({ "name": "Acme", "overwrite": true });
    let (_, again) = call(&app, "POST", "/api/projects/import", Some(doc)).await;
    let again: camerata_api_types::limits::ImportedLimits =
        serde_json::from_value(again["limits"].clone()).unwrap();
    assert_eq!(again.summary(), "No limits changed.");
}

/// Effort away from every default on this machine: Automatic effort off, Opus at low and the scan
/// pass at max.
fn save_effort_away_from_its_defaults() -> Value {
    let mut req = SaveLimitsReq::defaults();
    req.automatic_effort = false;
    req.tier_effort
        .insert("opus".to_string(), "low".to_string());
    req.stage_effort
        .insert("scan_pass".to_string(), "max".to_string());
    serde_json::to_value(req).unwrap()
}

/// #993 (PO ruling): no import reads effort, so an export does not write it. Neither Automatic
/// effort, nor the effort per model tier, nor the effort per inspection stage is in the file.
#[tokio::test]
async fn an_export_has_no_effort_field() {
    let (_state, app, id) = app_with_project();
    let (status, saved) = call(
        &app,
        "POST",
        &format!("/api/projects/{id}/limits"),
        Some(save_effort_away_from_its_defaults()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");

    let doc = export(&app, &id).await;
    for field in ["automatic_effort", "tier_effort", "stage_effort"] {
        assert!(
            doc["limits"].get(field).is_none(),
            "{field} is not exported: {}",
            doc["limits"]
        );
    }
}

/// #993: an export made before the ruling still carries effort. It imports normally with the
/// field ignored: this machine's effort is unchanged, and the summary says in one line that effort
/// settings were not brought in and this machine's apply.
#[tokio::test]
async fn an_older_export_with_effort_imports_and_leaves_this_machines_effort_unchanged() {
    let (state, app, id) = app_with_project();
    let (status, saved) = call(
        &app,
        "POST",
        &format!("/api/projects/{id}/limits"),
        Some(save_effort_away_from_its_defaults()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let before = state.projects.get(&id).unwrap().limits().unwrap();

    let doc = json!({
        "name": "Acme",
        "overwrite": true,
        "limits": {
            "run": { "agents_at_once": 2 },
            "automatic_effort": true,
            "tier_effort": { "opus": "max", "haiku": "low" },
            "stage_effort": { "scan_pass": "low", "rule_fit": "max" }
        }
    });
    let (_, imported) = call(&app, "POST", "/api/projects/import", Some(doc)).await;
    assert_eq!(imported["ok"], true, "{imported}");
    assert_eq!(imported["overwritten"], true, "{imported}");
    let after = state.projects.get(&id).unwrap().limits().unwrap();
    assert_eq!(after.agents_at_once(), 2, "the run limits import normally");
    assert!(!after.automatic_effort(), "this machine's Automatic effort");
    for tier in camerata_api_types::limits::ModelTier::ALL {
        assert_eq!(
            after.tier_effort(tier),
            before.tier_effort(tier),
            "{tier:?} keeps this machine's effort"
        );
    }
    for stage in camerata_api_types::limits::InspectionStage::ALL {
        assert_eq!(
            after.stage_effort(stage),
            before.stage_effort(stage),
            "{stage:?} keeps this machine's effort"
        );
    }

    let summary: camerata_api_types::limits::ImportedLimits =
        serde_json::from_value(imported["limits"].clone()).unwrap();
    assert!(
        summary
            .summary()
            .contains("Effort settings were not brought in: this machine's effort settings apply."),
        "{}",
        summary.summary()
    );

    // A new project from the same older file starts with this machine's effort defaults.
    let fresh_state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let fresh = router(fresh_state.clone());
    let doc = json!({
        "name": "Acme older export",
        "limits": { "automatic_effort": false, "tier_effort": { "opus": "low" } }
    });
    let (_, created) = call(&fresh, "POST", "/api/projects/import", Some(doc)).await;
    assert_eq!(created["ok"], true, "{created}");
    let new_id = created["project"]["id"].as_str().unwrap().to_string();
    let limits = fresh_state.projects.get(&new_id).unwrap().limits().unwrap();
    assert!(limits.automatic_effort(), "the default Automatic effort");
    let summary: camerata_api_types::limits::ImportedLimits =
        serde_json::from_value(created["limits"].clone()).unwrap();
    assert!(
        summary
            .summary()
            .contains("Effort settings were not brought in"),
        "{}",
        summary.summary()
    );
}
