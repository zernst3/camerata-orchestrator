//! The name hint (#461): one reviewed list of words that suggest personal data, matched on
//! whole words of a name. A hint from the name alone, never a claim: the map says "name suggests
//! personal data", and deciding what is personal or regulated data is out of scope.

use crate::ai_app::extractors::prompts::trace::words;

/// The reviewed list, sorted. A name suggests personal data when one of its words, or two or
/// three of its words run together (`first_name`, `date_of_birth`), is on it.
pub const PERSONAL_DATA_NAMES: &[&str] = &[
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
];

/// Whether a name suggests personal data.
pub fn name_suggests_personal_data(name: &str) -> bool {
    let words = words(name);
    for start in 0..words.len() {
        let mut joined = String::new();
        for word in words.iter().skip(start).take(3) {
            joined.push_str(word);
            if PERSONAL_DATA_NAMES.binary_search(&joined.as_str()).is_ok() {
                return true;
            }
        }
    }
    false
}
