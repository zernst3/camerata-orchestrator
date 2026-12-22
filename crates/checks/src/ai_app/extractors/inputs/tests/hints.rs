//! The name hint: one reviewed list, matched on whole words of a name, and one wording.

use super::*;
use crate::ai_app::extractors::inputs::hints::{name_suggests_personal_data, PERSONAL_DATA_NAMES};

#[test]
fn the_reviewed_name_list_is_pinned() {
    assert_eq!(
        PERSONAL_DATA_NAMES,
        &[
            "address",
            "birthdate",
            "birthday",
            "dateofbirth",
            "dob",
            "email",
            "firstname",
            "fullname",
            "iban",
            "lastname",
            "mobile",
            "passport",
            "phone",
            "postcode",
            "ssn",
            "surname",
            "zipcode",
        ]
    );
}

#[test]
fn whole_words_of_a_name_match_and_parts_of_words_do_not() {
    for name in [
        "email",
        "customer.email",
        "customer_email",
        "customerEmail",
        "billing-address",
        "user.dateOfBirth",
        "date_of_birth",
        "FIRST_NAME",
        "phoneNumber",
        "ssn",
    ] {
        assert!(name_suggests_personal_data(name), "{name}");
    }
    for name in [
        "title",
        "lesson",
        "emailing_list_size",
        "dobby",
        "addresses_count_total_x",
        "productName",
        "",
    ] {
        assert!(!name_suggests_personal_data(name), "{name}");
    }
}

/// AC5: the words "personal data" appear only inside "name suggests personal data", in the map
/// and in the hint's own rendering.
#[test]
fn personal_data_appears_only_inside_the_hint_phrase() {
    assert_eq!(
        DataHint::NameSuggestsPersonalData.display_text(),
        "name suggests personal data"
    );
    let source = "from fastapi import FastAPI\nfrom openai import OpenAI\n\napp = FastAPI()\nclient = OpenAI()\n\n\n@app.post(\"/m\")\ndef m(body: MailRequest, extra):\n    return client.chat.completions.create(\n        model=\"acme-chat-small-1\",\n        messages=[{\"role\": \"user\", \"content\": f\"{body.email} {body.phone} {extra}\"}],\n    )\n";
    let json = inventory(&[("app/m.py", source)]).map.to_json().unwrap();
    let phrase = "name suggests personal data";
    assert!(json.contains(phrase), "{json}");
    let all = json.matches("personal data").count();
    let in_phrase = json.matches(phrase).count();
    assert_eq!(all, in_phrase, "{json}");
    let lower = json.to_lowercase();
    assert_eq!(lower.matches("personal data").count(), in_phrase, "{json}");
}
