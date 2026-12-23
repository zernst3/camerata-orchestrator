//! The forms of code an answer goes through without a field being read. Whatever is not listed
//! here may read one.

use crate::client_server::app::library::Answer;

pub(super) use crate::client_server::app::flow::only_compares;

/// What a part of a response says, apart from the data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Beside {
    /// Nothing about which answer it is.
    Nothing,
    /// Whether it is the good answer: what the code does with it has to be followed.
    Question,
    /// It asks the server again and gives the new answer to every place that has the data:
    /// `mutate` of SWR. With an argument it puts something else there.
    AsksAgain,
    /// It sends the request and gives the data back: `trigger` of SWR.
    Sends,
    NotKnown,
}

/// The part `key` of a response of the page (`Answer::Response`) or of a library.
pub(super) fn is_beside(answer: Answer, key: &str) -> Beside {
    match (answer, key) {
        (_, "url" | "redirected" | "type") => Beside::Nothing,
        (_, "ok" | "status" | "statusText" | "headers") => Beside::Question,
        (Answer::Response, "bodyUsed") => Beside::Nothing,
        (
            Answer::Data,
            "config" | "request" | "isLoading" | "isValidating" | "isMutating" | "reset",
        ) => Beside::Nothing,
        (Answer::Data, "error") => Beside::Question,
        (Answer::Data, "mutate") => Beside::AsksAgain,
        (Answer::Data, "trigger") => Beside::Sends,
        _ => Beside::NotKnown,
    }
}
