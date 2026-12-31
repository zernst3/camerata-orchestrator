//! A schema that a function of the app puts together: `object({ port: text("..") }, ["port"])`.

use super::described_in;

const TEXT: &str =
    "const text = (description, extra = {}) => ({ type: \"string\", description, ...extra });";

fn described(helper: &str, schema: &str) -> String {
    let source = format!(
        "{TEXT}\n{helper}\nconst tools = [{{ name: \"tides\", description: \"d\", input_schema: {schema} }}];"
    );
    described_in(&source).join(", ")
}

#[test]
fn what_the_call_gives_stands_in_the_schema() {
    let call = "object({ port: text(\"x\") }, [\"port\"])";
    for helper in [
        "const object = (properties, required = []) => ({ type: \"object\", properties, required });",
        "function object(properties, required) { return { type: \"object\", properties: properties, required: required ?? [] }; }",
        "const object = (properties, required = []) => ({ type: \"object\", properties, ...(required.length ? { required } : {}), additionalProperties: false });",
        "const object = (properties, required = []) => ({ type: \"object\", properties, ...(required.length && { required }) });",
    ] {
        assert_eq!(described(helper, call), "tides(port) by code", "{helper}");
    }
}

/// What the caller leaves out is not required, unless the helper says so.
#[test]
fn a_default_of_the_helper_counts() {
    let call = "object({ port: text(\"x\") })";
    let plain = "const object = (properties, required = []) => ({ type: \"object\", properties, required });";
    assert_eq!(described(plain, call), "tides(port?) by code");
    let all = "const object = (properties) => ({ type: \"object\", properties, required: Object.keys(properties) });";
    assert_eq!(described(all, call), "tides(port) by code");
}

/// A helper that makes other names of them says nothing about the fields.
#[test]
fn a_helper_that_makes_other_fields_stays_open() {
    let call = "object({ port: text(\"x\") })";
    let made =
        "const object = (properties) => ({ type: \"object\", properties: snake(properties) });";
    assert_eq!(described(made, call), "tides(...) by code");
}
