//! The model call extractor's remaining silent drops (#872, after the round 3 review of PR 823):
//! each case either gives the call an entry or records why its model id is not determined.
//! Every case reads a small fixture file under `tests/fixtures/model-calls/silent-drops`. The
//! pins at the end hold three branches no test reached before (the parameter arm and the
//! nested-function skip of `function_declares`, the exact-module arm of `from_listed_sdk`).

use super::*;

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!(
            "../../../tests/fixtures/model-calls/silent-drops/",
            $name
        ))
    };
}

/// The call site whose model id is the literal `value`.
#[track_caller]
fn with_model<'a>(found: &'a [CallSite], value: &str) -> &'a CallSite {
    found
        .iter()
        .find(|s| s.model == literal(value))
        .unwrap_or_else(|| panic!("no call site with model {value}: {found:#?}"))
}

#[track_caller]
fn provider_reason(site: &CallSite) -> String {
    site.provider
        .reason()
        .unwrap_or_else(|| panic!("expected the provider not determined: {site:#?}"))
        .as_str()
        .to_string()
}

// ── 1: the legacy `completions` of the cloud clients that extend `Anthropic` ────────────────

#[test]
fn one_completions_on_the_aws_foundry_and_google_cloud_clients_are_call_sites() {
    let found = sites(&[("src/legacy.ts", fixture!("hosted_completions.ts"))]);
    assert_eq!(found.len(), 3, "{found:#?}");
    for (model, library, class) in [
        ("acme-legacy-aws", "@anthropic-ai/aws-sdk", "AnthropicAws"),
        (
            "acme-legacy-foundry",
            "@anthropic-ai/foundry-sdk",
            "AnthropicFoundry",
        ),
        (
            "acme-legacy-gcp",
            "@anthropic-ai/google-cloud-sdk",
            "AnthropicGoogleCloud",
        ),
    ] {
        let site = with_model(&found, model);
        assert_eq!(site.library, library);
        assert_eq!(operation(site), Some(Operation::Generation));
        assert!(provider_reason(site).contains(class), "{site:#?}");
    }
}

/// A module-level constant that aliases an imported cloud client class still names that class.
#[test]
fn one_a_class_alias_keeps_completions_on_the_three_extended_cloud_clients() {
    let found = sites(&[(
        "src/legacy_alias.ts",
        fixture!("hosted_completions_alias.ts"),
    )]);
    assert_eq!(found.len(), 3, "{found:#?}");
    for (model, library, class) in [
        ("acme-legacy-aws", "@anthropic-ai/aws-sdk", "AnthropicAws"),
        (
            "acme-legacy-foundry",
            "@anthropic-ai/foundry-sdk",
            "AnthropicFoundry",
        ),
        (
            "acme-legacy-gcp",
            "@anthropic-ai/google-cloud-sdk",
            "AnthropicGoogleCloud",
        ),
    ] {
        let site = with_model(&found, model);
        assert_eq!(site.library, library);
        assert_eq!(operation(site), Some(Operation::Generation));
        assert!(provider_reason(site).contains(class), "{site:#?}");
    }
}

#[test]
fn one_twin_completions_on_the_bedrock_and_vertex_clients_have_no_kind() {
    // Neither class has `completions`, so neither call is a generation. Each names a model on
    // a listed client, so since #998 each is an entry whose operation is not determined.
    for site in unlisted_only("src/legacy.ts", fixture!("hosted_completions_twin.ts"), 2) {
        assert!(
            provider_reason(&site).contains("customer's own cloud"),
            "{site:#?}"
        );
    }
}

// ── 2: an unlisted class of a listed SDK that shares a variable with a listed client ────────

#[test]
fn two_javascript_a_listed_and_an_unlisted_client_in_one_variable_keep_the_call() {
    let found = sites(&[("src/reply.ts", fixture!("unlisted_shares_variable.ts"))]);
    assert_eq!(found.len(), 2, "{found:#?}");
    let messages = with_model(&found, "acme-sonnet-1");
    assert_eq!(messages.library, "@anthropic-ai/sdk");
    assert_eq!(operation(messages), Some(Operation::Generation));
    assert!(provider_reason(messages).contains("more than one SDK"));
    // The listed client has the method and the Anthropic rows do not, so only `openai` is named;
    // the variable may hold the other class, so the provider is not settled.
    let chat = with_model(&found, "acme-chat-1");
    assert_eq!(chat.library, "openai");
    assert!(provider_reason(chat).contains("more than one SDK"));
}

#[test]
fn two_python_a_listed_and_an_unlisted_client_in_one_variable_keep_the_call() {
    let found = sites(&[("app/reply.py", fixture!("unlisted_shares_variable.py"))]);
    assert_eq!(found.len(), 2, "{found:#?}");
    let messages = with_model(&found, "acme-sonnet-1");
    assert_eq!(messages.library, "anthropic");
    assert!(provider_reason(messages).contains("more than one SDK"));
    let chat = with_model(&found, "acme-chat-1");
    assert_eq!(chat.library, "openai");
    assert!(provider_reason(chat).contains("more than one SDK"));
}

/// A conditional expression that chooses between a listed client and an unlisted class stores
/// both branches under the variable.
#[test]
fn two_a_conditional_expression_of_a_listed_client_and_an_unlisted_class_keeps_the_call() {
    for (path, source, messages_library, future_library) in [
        (
            "src/reply.ts",
            fixture!("conditional_unlisted.ts"),
            "@anthropic-ai/sdk",
            "@anthropic-ai/sdk or openai",
        ),
        (
            "app/reply.py",
            fixture!("conditional_unlisted.py"),
            "anthropic",
            "anthropic or openai",
        ),
    ] {
        let found = sites(&[(path, source)]);
        assert_eq!(found.len(), 2, "{path}: {found:#?}");
        let messages = with_model(&found, "acme-sonnet-1");
        assert_eq!(messages.library, messages_library, "{path}");
        assert_eq!(operation(messages), Some(Operation::Generation), "{path}");
        assert!(
            provider_reason(messages).contains("more than one SDK"),
            "{path}: {messages:#?}"
        );
        let future = with_model(&found, "acme-sonnet-2");
        assert_eq!(future.library, future_library, "{path}");
        assert!(operation(future).is_none(), "{path}: {future:#?}");
        let reason = future
            .operation
            .reason()
            .unwrap_or_else(|| panic!("{path}: expected no kind: {future:#?}"));
        assert!(
            reason.as_str().contains("not in the table"),
            "{path}: {reason}"
        );
    }
}

#[test]
fn two_an_inline_unlisted_class_is_a_call_site_with_the_model_not_determined() {
    for (path, source) in [
        ("src/reply.ts", fixture!("unlisted_inline.ts")),
        ("app/reply.py", fixture!("unlisted_inline.py")),
    ] {
        let site = one(path, source);
        assert!(model_reason(&site).contains("parameter `model`"), "{path}");
        let reason = provider_reason(&site);
        assert!(reason.contains("AnthropicNext"), "{path}: {reason}");
        assert!(reason.contains("does not list"), "{path}: {reason}");
    }
}

#[test]
fn two_an_unlisted_class_with_a_model_the_code_does_not_show_still_has_an_entry() {
    let site = one("src/reply.ts", fixture!("unlisted_hidden_model.ts"));
    assert_eq!(site.library, "@anthropic-ai/sdk");
    assert!(model_reason(&site).contains("built outside"));
}

#[test]
fn two_twin_a_class_from_an_unrelated_package_in_the_variable_has_no_kind() {
    // `messages.create` is not an OpenAI method, and the variable may hold a mailer. It names a
    // model on what may be a listed client, so since #998 it is an entry with no kind and the
    // provider not determined.
    let found = unlisted_only("src/send.ts", fixture!("unlisted_twin.ts"), 1);
    assert_eq!(found[0].library, "openai");
    assert!(provider_reason(&found[0]).contains("another object"));
}

// ── 3: Python `nonlocal` ────────────────────────────────────────────────────────────────────

#[test]
fn three_a_client_assigned_through_nonlocal_is_visible_in_the_enclosing_function() {
    let site = one("app/reply.py", fixture!("nonlocal_client.py"));
    assert_eq!(site.library, "anthropic");
    assert_eq!(site.model, literal("acme-sonnet-1"));
    assert!(provider_reason(&site).contains("more than one SDK"));
}

#[test]
fn three_nonlocal_binds_the_nearest_function_that_has_the_name() {
    let site = one("app/reply.py", fixture!("nonlocal_skips_a_function.py"));
    assert_eq!(site.model, literal("acme-sonnet-1"));
    assert!(provider_reason(&site).contains("more than one SDK"));
}

/// An import inside a function binds a local name, so a `nonlocal` in a nested function refers
/// to that function and not to a module-level variable of the same name.
#[test]
fn three_nonlocal_binds_an_imported_name_of_the_enclosing_function() {
    let found = sites(&[("app/reply.py", fixture!("nonlocal_import_binding.py"))]);
    assert_eq!(found.len(), 2, "{found:#?}");
    for model in ["acme-sonnet-1", "acme-sonnet-2"] {
        let site = with_model(&found, model);
        assert_eq!(site.library, "anthropic");
        assert_eq!(provider(&site), Some("anthropic"), "{site:#?}");
        assert_eq!(operation(&site), Some(Operation::Generation));
    }
}

#[test]
fn three_twin_a_local_of_the_same_name_without_nonlocal_stays_in_its_function() {
    let site = one("app/reply.py", fixture!("nonlocal_twin.py"));
    assert_eq!(site.library, "openai");
    assert_eq!(provider(&site), Some("openai"));
}

// ── 4: a later shorthand, computed key or accessor replaces the earlier value ───────────────

#[test]
fn four_a_later_shorthand_in_a_constant_object_replaces_the_value() {
    let site = one("src/a.ts", fixture!("later_shorthand_constant.ts"));
    assert_eq!(site.model.value(), Some("acme-b"), "{:?}", site.model);
}

#[test]
fn four_a_later_computed_key_with_a_literal_replaces_the_value() {
    let found = sites(&[("src/a.ts", fixture!("later_literal_computed_key.ts"))]);
    let models: Vec<Option<&str>> = found.iter().map(|s| s.model.value()).collect();
    assert_eq!(
        models,
        vec![Some("acme-b"), Some("acme-c"), Some("acme-d")],
        "{found:#?}"
    );
}

/// A string escape that spells `model` in a key still names the key: a later computed key and a
/// later pair key with the escape replace the earlier value.
#[test]
fn four_a_later_escaped_key_literal_replaces_the_value() {
    let found = sites(&[("src/a.ts", fixture!("later_escaped_key.ts"))]);
    let models: Vec<Option<&str>> = found.iter().map(|s| s.model.value()).collect();
    assert_eq!(
        models,
        vec![Some("acme-b"), Some("acme-c"), Some("acme-d")],
        "{found:#?}"
    );
}

#[test]
fn four_a_later_computed_key_leaves_the_model_not_determined() {
    let found = sites(&[("src/a.ts", fixture!("later_computed_key.ts"))]);
    assert_eq!(found.len(), 3, "{found:#?}");
    for site in &found {
        let reason = model_reason(site);
        assert!(reason.contains("computes"), "{reason}");
    }
}

#[test]
fn four_a_later_accessor_leaves_the_model_not_determined() {
    let site = one("src/a.ts", fixture!("later_accessor.ts"));
    assert!(!model_reason(&site).is_empty());
}

#[test]
fn four_python_a_later_computed_dict_key_leaves_the_model_not_determined() {
    let site = one("app/a.py", fixture!("later_computed_key.py"));
    assert!(model_reason(&site).contains("computes"));
}

#[test]
fn four_twin_computed_and_other_keys_before_the_model_key_do_not_replace_it() {
    let found = sites(&[("src/a.ts", fixture!("later_key_twin.ts"))]);
    let models: Vec<Option<&str>> = found.iter().map(|s| s.model.value()).collect();
    assert_eq!(models, vec![Some("acme-a"), Some("acme-b")], "{found:#?}");
    let site = one("app/a.py", fixture!("later_key_twin.py"));
    assert_eq!(site.model.value(), Some("acme-a"));
}

// ── Round 1 review of PR 961 ────────────────────────────────────────────────────────────────

/// The client-elsewhere reason of a call the shape rule recognized.
const SHAPE_RULE: &str = "recognized by its shape";

/// An unlisted class whose vendor rows lack the method is no reason to drop the call: it stays
/// open to the shape rule, as it was before #872, stored or inline.
#[test]
fn review_javascript_an_unlisted_class_without_the_method_falls_to_the_shape_rule() {
    let found = sites(&[("src/a.ts", fixture!("unlisted_no_method.ts"))]);
    assert_eq!(found.len(), 2, "{found:#?}");
    for model in ["acme-chat-1", "acme-chat-2"] {
        let site = with_model(&found, model);
        assert_eq!(site.library, "openai");
        assert!(provider_reason(site).contains(SHAPE_RULE), "{site:#?}");
    }
}

#[test]
fn review_python_an_unlisted_class_without_the_method_falls_to_the_shape_rule() {
    let found = sites(&[("app/a.py", fixture!("unlisted_no_method.py"))]);
    assert_eq!(found.len(), 2, "{found:#?}");
    for model in ["acme-chat-1", "acme-chat-2"] {
        let site = with_model(&found, model);
        assert_eq!(site.library, "openai");
        assert!(provider_reason(site).contains(SHAPE_RULE), "{site:#?}");
    }
}

/// A listed constructor (`new ChatOpenAI(...)`) is its own call site, not an unlisted class: a
/// call on the variable it is stored in stays open to the shape rule and never says the table
/// does not list the class.
#[test]
fn review_a_listed_constructor_is_never_read_as_an_unlisted_class() {
    let found = sites(&[("src/a.ts", fixture!("listed_constructor_receiver.ts"))]);
    assert_eq!(found.len(), 2, "{found:#?}");
    assert_eq!(with_model(&found, "acme-a").library, "@langchain/openai");
    let call = with_model(&found, "acme-b");
    assert!(provider_reason(call).contains(SHAPE_RULE), "{call:#?}");
    for site in &found {
        let reason = site.provider.reason().map(|r| r.as_str()).unwrap_or("");
        assert!(!reason.contains("does not list"), "{site:#?}");
    }
}

/// A computed key before the second model key (`modelName`) does not hide it.
#[test]
fn review_a_computed_key_before_the_second_model_key_keeps_its_value() {
    let site = one("src/a.ts", fixture!("computed_key_before_second_key.ts"));
    assert_eq!(site.model, literal("acme-a"));
}

/// A computed key with no model key is like a spread: it does not make a like-named method on
/// a receiver the file does not construct a model call.
#[test]
fn review_twin_a_computed_key_with_no_model_key_gives_no_shape_entry() {
    none("src/a.ts", fixture!("computed_key_no_model_twin.ts"));
}

/// On a listed client, a computed key with no model key before it is not called a later key.
#[test]
fn review_a_computed_key_with_no_model_key_on_a_listed_client_is_not_a_later_key() {
    let site = one("src/a.ts", fixture!("computed_key_no_model_listed.ts"));
    let reason = model_reason(&site);
    assert!(reason.contains("computes"), "{reason}");
    assert!(!reason.contains("later"), "{reason}");
}

/// A constant object or dict with a computed key and no named model key: no later key either.
#[test]
fn review_a_constant_with_only_a_computed_key_is_not_a_later_key() {
    for (path, source) in [
        ("src/a.ts", fixture!("computed_key_no_named_constant.ts")),
        ("app/a.py", fixture!("computed_key_no_named_constant.py")),
    ] {
        let site = one(path, source);
        let reason = model_reason(&site);
        assert!(!reason.contains("later"), "{path}: {reason}");
    }
}

/// A dict with only a computed key and a `**` after it has no `model` key to replace: the
/// reason stays "computed at runtime", not "spreads another object after its `model` key"
/// (round 2 review of PR 961).
#[test]
fn review_python_a_computed_key_then_a_splat_is_no_spread_after_the_model_key() {
    let site = one("app/a.py", fixture!("computed_key_then_splat.py"));
    let reason = model_reason(&site);
    assert!(reason.contains("computed at runtime"), "{reason}");
    assert!(!reason.contains("spreads"), "{reason}");
}

/// The fix keeps item 4: a computed key after the model key still gives an entry on a receiver
/// the file does not construct, with the model not determined.
#[test]
fn review_a_computed_key_after_the_model_key_still_gives_an_entry() {
    let site = one(
        "src/a.ts",
        fixture!("computed_key_after_model_unknown_receiver.ts"),
    );
    assert!(model_reason(&site).contains("later"), "{site:#?}");
}

// ── Pins for branches no test reached ───────────────────────────────────────────────────────

/// `function_declares`, parameter arm: an assignment to a parameter stays in its function, so
/// the module's client keeps its own provider.
#[test]
fn pin_an_assignment_to_a_parameter_stays_in_the_function() {
    let found = sites(&[("src/a.ts", fixture!("pin_parameter_scope.ts"))]);
    assert_eq!(found.len(), 2, "{found:#?}");
    let chat = with_model(&found, "acme-chat-1");
    assert_eq!(provider(chat), Some("openai"));
    assert_eq!(chat.library, "openai");
}

/// `function_declares`, nested-function skip: a `let client` inside a nested function does not
/// make the outer function declare `client`, so its assignment writes the module's variable.
#[test]
fn pin_a_declaration_in_a_nested_function_does_not_scope_the_outer_assignment() {
    let site = one("src/a.ts", fixture!("pin_nested_declaration.ts"));
    assert_eq!(site.model, literal("acme-sonnet-1"));
    assert_eq!(site.library, "@anthropic-ai/sdk");
}

/// `from_listed_sdk`, exact arm for a module with no npm scope: an unlisted class of `openai`
/// stays open to the table instead of being taken for an unrelated class.
#[test]
fn pin_an_unlisted_class_of_an_unscoped_listed_module_stays_open() {
    let site = one("src/a.ts", fixture!("pin_unscoped_listed_module.ts"));
    assert_eq!(site.model, literal("acme-chat-1"));
    assert_eq!(site.library, "openai");
    assert!(site.provider.reason().is_some(), "{site:#?}");
}

// ── Round 2 review of PR 1336 ──────────────────────────────────────────────────────────────

/// A conditional fallback whose other branch is not a construction keeps the provider open:
/// the variable may hold another object beside the client.
#[test]
fn round2_js_conditional_other_branch_keeps_the_provider_open() {
    let site = one("src/a.ts", fixture!("conditional_fallback.ts"));
    assert_eq!(site.model, literal("acme-coalesce-1"));
    assert_eq!(site.library, "openai");
    assert!(
        provider_reason(&site).contains("another object"),
        "{site:#?}"
    );
}

#[test]
fn round2_python_conditional_other_branch_keeps_the_provider_open() {
    let site = one("app/a.py", fixture!("conditional_fallback.py"));
    assert_eq!(site.model, literal("acme-or-1"));
    assert_eq!(site.library, "openai");
    assert!(
        provider_reason(&site).contains("another object"),
        "{site:#?}"
    );
}

/// A provider factory variable that gets a second factory or a non-factory branch is not
/// determined: the code chooses the provider at runtime.
#[test]
fn round2_a_provider_factory_with_a_second_branch_is_not_determined() {
    let found = sites(&[("src/a.ts", fixture!("factory_branches.ts"))]);
    assert_eq!(found.len(), 2, "{found:#?}");
    for model in ["acme-two-factories", "acme-non-factory"] {
        let site = with_model(&found, model);
        assert!(site.provider.reason().is_some(), "{site:#?}");
    }
}

/// Every operator in the JavaScript logical fallback arm stores both branches.
#[test]
fn round3_javascript_logical_operator_arm_stores_both_branches() {
    let found = sites(&[("src/a.ts", fixture!("logical_fallbacks.ts"))]);
    assert_eq!(found.len(), 3, "{found:#?}");
    for model in [
        "acme-fallback-coalesce",
        "acme-fallback-or",
        "acme-fallback-and",
    ] {
        let site = with_model(&found, model);
        assert_eq!(site.library, "openai");
        assert!(
            provider_reason(&site).contains("another object"),
            "{site:#?}"
        );
    }
}

/// The Python boolean operator arm stores both branches for `or` and `and`.
#[test]
fn round3_python_boolean_operator_arm_stores_both_branches() {
    let found = sites(&[("app/a.py", fixture!("logical_fallbacks.py"))]);
    assert_eq!(found.len(), 2, "{found:#?}");
    for model in ["acme-fallback-py-or", "acme-fallback-py-and"] {
        let site = with_model(&found, model);
        assert_eq!(site.library, "openai");
        assert!(
            provider_reason(&site).contains("another object"),
            "{site:#?}"
        );
    }
}

/// A plain `import client` binds the name in the enclosing function, so `nonlocal` refers to it.
#[test]
fn round3_python_plain_import_binds_nonlocal_name() {
    let found = sites(&[("app/a.py", fixture!("nonlocal_plain_imports.py"))]);
    assert_eq!(found.len(), 2, "{found:#?}");
    let site = with_model(&found, "acme-plain-import");
    assert_eq!(site.library, "anthropic");
    assert_eq!(provider(&site), Some("anthropic"), "{site:#?}");
    assert_eq!(operation(&site), Some(Operation::Generation));
}

/// A plain `from myapp import client` binds the name in the enclosing function too.
#[test]
fn round3_python_from_import_binds_nonlocal_name() {
    let found = sites(&[("app/a.py", fixture!("nonlocal_plain_imports.py"))]);
    assert_eq!(found.len(), 2, "{found:#?}");
    let site = with_model(&found, "acme-from-import");
    assert_eq!(site.library, "anthropic");
    assert_eq!(provider(&site), Some("anthropic"), "{site:#?}");
    assert_eq!(operation(&site), Some(Operation::Generation));
}

/// An import inside an `if` or `try` of the enclosing function binds the name there too.
#[test]
fn round3_python_nested_block_import_binds_nonlocal_name() {
    let found = sites(&[("app/a.py", fixture!("nonlocal_nested_import_binding.py"))]);
    assert_eq!(found.len(), 2, "{found:#?}");
    for model in ["acme-if-import", "acme-try-import"] {
        let site = with_model(&found, model);
        assert_eq!(site.library, "anthropic");
        assert_eq!(provider(&site), Some("anthropic"), "{site:#?}");
        assert_eq!(operation(&site), Some(Operation::Generation));
    }
}

/// A module-level const that aliases an imported namespace still names the class it calls.
#[test]
fn six_a_namespace_alias_keeps_the_extended_cloud_client() {
    let site = one("src/a.ts", fixture!("namespace_alias.ts"));
    assert_eq!(site.model, literal("acme-legacy-ns-alias"));
    assert_eq!(site.library, "@anthropic-ai/aws-sdk");
    assert_eq!(operation(&site), Some(Operation::Generation));
    assert!(provider_reason(&site).contains("AnthropicAws"), "{site:#?}");
}
