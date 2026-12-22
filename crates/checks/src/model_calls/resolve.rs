//! Shared model-id rules for both languages: how a literal becomes a model id, which literals
//! are never copied and the plain-sentence reasons a model id is not determined.

use crate::ai_app::inventory::{Fact, ModelId, Operation, Reason};

use super::table::Shape;

/// The longest model id the map copies from the code. A longer literal in the model position is
/// not a model id anyone wrote by hand, so it is recorded as not determined.
pub const MAX_MODEL_ID_CHARS: usize = 128;

/// How deep a constant may refer to another constant before the extractor stops following it
/// (`const A = B; const B = A` must not loop).
pub(crate) const MAX_CONSTANT_HOPS: usize = 8;

/// A reason from text the extractor wrote (never blank).
pub(crate) fn because(text: impl Into<String>) -> Reason {
    Reason::new(text).unwrap_or_else(|_| Reason::not_extracted())
}

pub(crate) fn not_determined(text: impl Into<String>) -> ModelId {
    ModelId::NotDetermined {
        reason: because(text),
    }
}

/// Why a file was not read: it is nested deeper than the syntax walkers accept.
pub(crate) fn too_nested() -> Reason {
    because(format!(
        "the file is nested more than {} levels deep, too deep to read safely, so its model calls \
         were not extracted",
        crate::extract::nesting::MAX_TREE_NESTING
    ))
}

/// A string literal in the model position, as a model id, or not determined when it must not be
/// copied.
pub(crate) fn literal(value: &str) -> ModelId {
    match refusal(value) {
        Some(reason) => not_determined(reason),
        None => ModelId::Literal {
            value: value.to_string(),
        },
    }
}

/// A same-file constant resolved to a literal.
pub(crate) fn constant(name: &str, value: &str) -> ModelId {
    match refusal(value) {
        Some(reason) => not_determined(reason),
        None => ModelId::FromConstant {
            name: name.to_string(),
            value: value.to_string(),
        },
    }
}

/// The default of an environment lookup.
pub(crate) fn environment_default(variable: &str, default: &str) -> ModelId {
    match refusal(default) {
        Some(reason) => not_determined(reason),
        None => ModelId::EnvironmentDefault {
            variable: variable.to_string(),
            default: default.to_string(),
        },
    }
}

/// A resolved model id stated through a constant: a literal reached through `name` becomes a
/// [`ModelId::FromConstant`]; anything else is kept as it is.
pub(crate) fn through_constant(name: &str, resolved: ModelId) -> ModelId {
    match resolved {
        ModelId::Literal { value } => constant(name, &value),
        other => other,
    }
}

/// Why a literal is not copied into the map, or `None` when it may be.
fn refusal(value: &str) -> Option<String> {
    if value.trim().is_empty() {
        return Some("the model id in the code is an empty string".to_string());
    }
    if value.chars().count() > MAX_MODEL_ID_CHARS {
        return Some(format!(
            "the literal in the model position is longer than {MAX_MODEL_ID_CHARS} characters, \
             so it is not copied"
        ));
    }
    if looks_like_secret(value) {
        return Some(
            "the literal in the model position looks like a key or token, so it is not copied"
                .to_string(),
        );
    }
    None
}

/// A key or token shape: a known key prefix, or a long run of letters and digits with no
/// separator a model id would carry.
pub(crate) fn looks_like_secret(value: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "sk-",
        "sk_",
        "pk-",
        "rk-",
        "AIza",
        "xai-",
        "gsk_",
        "hf_",
        "ghp_",
        "gho_",
        "github_pat_",
        "xox",
        "eyJ",
        "Bearer ",
        "AKIA",
    ];
    if PREFIXES.iter().any(|p| value.starts_with(p)) {
        return true;
    }
    let long = value.len() >= 32;
    let no_separator = !value.contains(['-', '.', '/', ':', ' ', '@']);
    let has_digit = value.chars().any(|c| c.is_ascii_digit());
    let has_letter = value.chars().any(|c| c.is_ascii_alphabetic());
    long && no_separator && has_digit && has_letter
}

// ── Reasons ─────────────────────────────────────────────────────────────────────────────────

pub(crate) fn parameter(name: &str, function: &str) -> ModelId {
    not_determined(format!(
        "the model id is the parameter `{name}` of `{function}`, so the caller decides it"
    ))
}

pub(crate) fn imported(name: &str, module: &str) -> ModelId {
    not_determined(format!(
        "the model id `{name}` is imported from `{module}`; imports into other files are not \
         followed"
    ))
}

pub(crate) fn local_variable(name: &str) -> ModelId {
    not_determined(format!(
        "the model id is `{name}`, a variable set inside the function; only module-level \
         constants are resolved"
    ))
}

pub(crate) fn module_variable(name: &str) -> ModelId {
    not_determined(format!(
        "the model id is `{name}`, a module-level variable that is not a constant, so its value \
         at the call is not settled"
    ))
}

pub(crate) fn reassigned(name: &str) -> ModelId {
    not_determined(format!(
        "the model id is `{name}`, which is assigned more than once in the file, so its value at \
         the call is not settled"
    ))
}

pub(crate) fn undefined_name(name: &str) -> ModelId {
    not_determined(format!(
        "the model id is `{name}`, which is not defined in this file"
    ))
}

pub(crate) fn env_without_default(variable: &str) -> ModelId {
    not_determined(format!(
        "the model id is read from the environment variable `{variable}` with no default in the \
         code"
    ))
}

pub(crate) fn computed() -> ModelId {
    not_determined("the model id is computed at runtime in a way the code does not settle")
}

pub(crate) fn template() -> ModelId {
    not_determined("the model id is a template string built at runtime")
}

/// A constant object or dict ends with a spread (`...overrides`, `**overrides`) after the key
/// that holds the model id, and the spread can replace it.
pub(crate) fn overridden_by_spread(name: &str, key: &str) -> ModelId {
    not_determined(format!(
        "`{name}` spreads another object after its `{key}` key, which can replace the model id, \
         so it is not determined"
    ))
}

/// An object member whose key the code computes (`[key]: ...`, a Python dict key that is not a
/// string literal) follows the model key, so it can replace the model id (#872).
pub(crate) fn computed_key() -> ModelId {
    not_determined(
        "a later key in the same object is one the code computes when it runs, which can replace \
         the model id, so it is not determined",
    )
}

/// An options object names no model key but has a member whose key the code computes, which
/// may be the model key: the model id is not shown at the call, as with a spread.
pub(crate) fn computed_key_may_be_model() -> ModelId {
    not_determined(
        "the object names no model key, and a key in it is one the code computes when it runs, \
         which can be the model key, so the model id is not determined",
    )
}

pub(crate) fn request_built_elsewhere() -> ModelId {
    not_determined(
        "the request is built outside this call, so the model id it carries is not determined",
    )
}

pub(crate) fn no_model_named() -> ModelId {
    not_determined("the call names no model, so the library's default model applies")
}

pub(crate) fn too_many_hops() -> ModelId {
    not_determined(format!(
        "the model id goes through more than {MAX_CONSTANT_HOPS} constants, which are not \
         followed further"
    ))
}

// ── Provider and operation ──────────────────────────────────────────────────────────────────

pub(crate) fn provider(name: &str) -> Fact<String> {
    Fact::determined(name.to_string())
}

pub(crate) fn provider_not_determined(text: impl Into<String>) -> Fact<String> {
    Fact::not_determined(because(text))
}

pub(crate) fn hosted_client(class: &str) -> Fact<String> {
    provider_not_determined(format!(
        "the client is `{class}`, which reaches the model through the customer's own cloud \
         deployment, so the provider is not settled by the code"
    ))
}

/// A provider factory variable assigned in more than one branch or beside another value, so
/// the code chooses the provider at runtime.
pub(crate) fn provider_factory_not_determined() -> Fact<String> {
    provider_not_determined(
        "the variable may hold providers made by more than one factory or by another value, and \
         the code chooses which at runtime, so the provider is not determined",
    )
}

pub(crate) fn own_base_url() -> Fact<String> {
    provider_not_determined(
        "the client sets its own base URL, so the provider is whichever service that URL points \
         at",
    )
}

pub(crate) fn client_elsewhere() -> Fact<String> {
    provider_not_determined(
        "the client is made in another file, which is not followed, so its provider is not \
         determined; the call is recognized by its shape",
    )
}

/// One variable holds an SDK client in one branch and an object that is not one (an imported
/// class that is not an SDK client) in another.
pub(crate) fn client_or_other_object() -> Fact<String> {
    provider_not_determined(
        "the variable may hold an SDK client or another object, and the code chooses which at \
         runtime, so the provider is not determined",
    )
}

/// The client is a class of a listed SDK that the table does not list (#872).
pub(crate) fn unlisted_class(class: &str, module: &str) -> Fact<String> {
    provider_not_determined(format!(
        "the client is `{class}` from `{module}`, a class the table of SDKs does not list, so \
         the provider is not determined; the call is recognized by the shape of its SDK's methods"
    ))
}

pub(crate) fn several_sdks() -> Fact<String> {
    provider_not_determined(
        "the variable holds clients of more than one SDK, and the code chooses which one at \
         runtime, so the provider is not determined",
    )
}

/// The model value of a Vercel AI SDK call is made by `name`, from `module`, which the table
/// does not list: a provider package outside the table, or another file of the repo.
pub(crate) fn outside_model_value(name: &str, module: &str) -> (ModelId, Fact<String>) {
    let text = if is_relative(module) {
        format!(
            "the model value is made by `{name}` from `{module}`, another file, which is not \
             followed"
        )
    } else {
        format!(
            "the model value is made by `{name}` from the provider package `{module}`, which is \
             outside the table of SDKs this extractor reads"
        )
    };
    (not_determined(text.clone()), provider_not_determined(text))
}

fn is_relative(module: &str) -> bool {
    module.starts_with('.') || module.starts_with('/')
}

/// A LangChain provider key the table does not map to one of its provider names.
pub(crate) fn unmapped_provider_key(key: &str) -> Fact<String> {
    provider_not_determined(format!(
        "LangChain's provider key `{key}` is not one of the providers this table maps, so the \
         provider is not named"
    ))
}

/// A `model_provider` keyword that is not in LangChain's provider list. The key is the client's
/// own text, so it is not repeated.
pub(crate) fn unknown_provider_key() -> Fact<String> {
    provider_not_determined(
        "the `model_provider` keyword names a key that is not in LangChain's provider list, so the \
         provider is not determined",
    )
}

pub(crate) fn gateway_string() -> Fact<String> {
    provider_not_determined(
        "the model is a gateway string, so the provider is chosen by the gateway at runtime",
    )
}

pub(crate) fn operation(shape: &Shape) -> Fact<Operation> {
    match shape.operation {
        Some(op) => Fact::determined(op),
        None => Fact::not_determined(because(
            "the call makes a model object; the operation is whichever method the code calls on \
             it later",
        )),
    }
}

/// A method the table of SDK methods does not list, called with a `model` key on a client (#998).
pub(crate) fn unlisted_method(path: &str) -> Fact<Operation> {
    Fact::not_determined(because(format!(
        "the method `{path}` is not in the table of SDK methods this extractor reads, so the kind \
         of call is not determined; it is listed because it names a model on an SDK client"
    )))
}

/// A function the table of SDK functions does not list, imported from a listed SDK module and
/// called with a `model` key (#1025): the next function an SDK exports, or one the table left
/// out.
pub(crate) fn unlisted_function(name: &str, module: &str) -> Fact<Operation> {
    Fact::not_determined(because(format!(
        "the function `{name}` from `{module}` is not in the table of SDK functions this \
         extractor reads, so the kind of call is not determined; it is listed because it names a \
         model and comes from an SDK's module"
    )))
}

/// A class the table of SDK constructors does not list, imported from a listed SDK module and
/// constructed with a model (#1065): the next wrapper class an SDK adds, or one the table left
/// out.
pub(crate) fn unlisted_constructor(name: &str, module: &str) -> Fact<Operation> {
    Fact::not_determined(because(format!(
        "the class `{name}` from `{module}` is not in the table of SDK constructors this \
         extractor reads, so the kind of call is not determined; it is listed because it names \
         a model and comes from an SDK's module"
    )))
}

/// The provider of a class the table of SDK constructors does not list (#1065).
pub(crate) fn unlisted_constructor_provider(name: &str, module: &str) -> Fact<String> {
    provider_not_determined(format!(
        "the class `{name}` from `{module}` is not in the table of SDK constructors this \
         extractor reads, so the provider is not determined; the call is listed because it \
         names a model"
    ))
}

/// The operation shared by every shape, or not determined when they disagree.
pub(crate) fn shared_operation(shapes: &[&Shape]) -> Fact<Operation> {
    let first = shapes.first().and_then(|s| s.operation);
    if first.is_some() && shapes.iter().all(|s| s.operation == first) {
        shapes.first().map(|s| operation(s)).unwrap_or_default()
    } else {
        Fact::not_determined(because(
            "the call's shape belongs to SDKs whose operations differ",
        ))
    }
}
