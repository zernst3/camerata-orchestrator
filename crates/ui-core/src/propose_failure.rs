//! Why a Propose rules attempt failed, in words the operator can act on (#1187).
//!
//! Pure logic, no rendering framework (RUST-HEADLESS-CORE-1). The desktop turns what it really got
//! back (a transport error, an HTTP status, a report that names no repository) into one
//! [`ProposeFailure`]; this module owns the cause names and the plain sentence for each. A cause
//! the desktop cannot place is [`ProposeFailure::Unknown`]: it still has a sentence and a Retry,
//! never silence.

/// The cause of a failed Propose rules attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProposeFailure {
    /// No model key is set, or the one set was rejected.
    NoKey,
    /// The model answered and refused the request.
    ModelRefused,
    /// The service could not be reached.
    Network,
    /// The attempt took too long and was stopped.
    Timeout,
    /// A repository could not be read. Carries the server's own sentence, which names it.
    RepoUnreadable(String),
    /// The server refused the request and said why (a folder that is gone, say). Carries its
    /// sentence.
    Refused(String),
    /// Something else. Carries what the desktop saw, so the operator can report it.
    Unknown(String),
}

impl ProposeFailure {
    /// The cause of a non-success HTTP status. The statuses follow the failure classes of a model
    /// call (`camerata_llm::failure::FailureClass`): 401 and 403 a credential or account problem,
    /// 422 an answer the model refused or could not be used, 408 and 504 a timeout, 502 and 503 a
    /// service that could not be reached. Propose rules makes no model call, so the server does not
    /// return these itself today; they are what a layer in front of it, or a later model step,
    /// would. Any other status is [`Self::Unknown`], with the status and what was said.
    pub fn from_status(status: u16, detail: &str) -> Self {
        match status {
            401 | 403 => Self::NoKey,
            422 => Self::ModelRefused,
            408 | 504 => Self::Timeout,
            502 | 503 => Self::Network,
            _ => {
                let said = detail.trim();
                if said.is_empty() {
                    Self::Unknown(format!("HTTP {status}"))
                } else {
                    Self::Unknown(format!("HTTP {status}: {said}"))
                }
            }
        }
    }

    /// The cause of a request that never got an HTTP answer. `timed_out` is the client's own
    /// timeout, `unreachable` a refused or dropped connection. A timeout wins: a request that ran
    /// out of time also looks unreachable.
    pub fn from_transport(timed_out: bool, unreachable: bool, detail: &str) -> Self {
        if timed_out {
            Self::Timeout
        } else if unreachable {
            Self::Network
        } else {
            Self::Unknown(detail.trim().to_string())
        }
    }

    /// A short stable name for the cause, for logs and the page's `data-cause`.
    pub fn cause(&self) -> &'static str {
        match self {
            Self::NoKey => "no_key",
            Self::ModelRefused => "model_refused",
            Self::Network => "network",
            Self::Timeout => "timeout",
            Self::RepoUnreadable(_) => "repo_unreadable",
            Self::Refused(_) => "refused",
            Self::Unknown(_) => "unknown",
        }
    }

    /// The sentence the operator reads. It names what happened and what to do next, and says
    /// inspection, never scan.
    pub fn message(&self) -> String {
        match self {
            Self::NoKey => "Proposing rules could not start: no model key is set, or the one set was \
                            rejected. Add an Anthropic key in Settings, then press Retry."
                .to_string(),
            Self::ModelRefused => "The model refused the request, so no rules were proposed. Press \
                                   Retry; if it refuses again, choose another model in the inspection \
                                   settings."
                .to_string(),
            Self::Network => "Proposing rules could not be completed because the service could not be \
                              reached. Check the connection, then press Retry."
                .to_string(),
            Self::Timeout => "Proposing rules took too long and was stopped. Press Retry; a large \
                              repository can need a second try."
                .to_string(),
            Self::RepoUnreadable(detail) => format!(
                "No repository could be read, so no rules were proposed: {detail}. Check that each \
                 repository's folder is still there, then press Retry."
            ),
            Self::Refused(why) => format!(
                "Proposing rules was refused: {} Fix that, then press Retry.",
                why.trim()
            ),
            Self::Unknown(detail) => {
                let seen = if detail.trim().is_empty() {
                    "nothing more was reported".to_string()
                } else {
                    detail.trim().to_string()
                };
                format!(
                    "Proposing rules failed for a reason Camerata does not recognise ({seen}). \
                     Press Retry; if it fails again, send that detail to support."
                )
            }
        }
    }
}

/// The repositories asked for that the report does not name: the ones that could not be read
/// when some others could (a partial proposal). The server echoes each readable repository as it
/// was asked for, so this is a plain difference, in the order asked, each once.
pub fn missing_repos(asked: &[String], read: &[String]) -> Vec<String> {
    let mut missing: Vec<String> = Vec::new();
    for repo in asked {
        if !read.contains(repo) && !missing.contains(repo) {
            missing.push(repo.clone());
        }
    }
    missing
}

/// The notice for a partial proposal: the rules shown came from the repositories that could be
/// read, `missing` were not read, and `said` is the server's own account of why (it names each).
/// Says inspection, never scan; ends with the way on.
pub fn partial_message(missing: &[String], said: Option<&str>) -> String {
    let names = match missing {
        [] => String::new(),
        [only] => only.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    let why = said
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!(" {s}."))
        .unwrap_or_default();
    format!(
        "These rules come from the repositories that could be read. Not read: {names}.{why} \
         Fix their folders, then press Propose rules again to include them."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_status_class_maps_to_its_cause() {
        assert_eq!(ProposeFailure::from_status(401, ""), ProposeFailure::NoKey);
        assert_eq!(ProposeFailure::from_status(403, ""), ProposeFailure::NoKey);
        assert_eq!(
            ProposeFailure::from_status(422, ""),
            ProposeFailure::ModelRefused
        );
        assert_eq!(
            ProposeFailure::from_status(408, ""),
            ProposeFailure::Timeout
        );
        assert_eq!(
            ProposeFailure::from_status(504, ""),
            ProposeFailure::Timeout
        );
        assert_eq!(
            ProposeFailure::from_status(502, ""),
            ProposeFailure::Network
        );
        assert_eq!(
            ProposeFailure::from_status(503, ""),
            ProposeFailure::Network
        );
    }

    #[test]
    fn an_unplaced_status_is_unknown_and_keeps_what_was_seen() {
        let failure = ProposeFailure::from_status(500, "boom");
        assert_eq!(failure, ProposeFailure::Unknown("HTTP 500: boom".into()));
        // No body: the status alone is kept.
        assert_eq!(
            ProposeFailure::from_status(418, "  "),
            ProposeFailure::Unknown("HTTP 418".into())
        );
    }

    #[test]
    fn a_transport_error_is_a_timeout_before_it_is_a_network_problem() {
        assert_eq!(
            ProposeFailure::from_transport(true, true, "x"),
            ProposeFailure::Timeout
        );
        assert_eq!(
            ProposeFailure::from_transport(false, true, "x"),
            ProposeFailure::Network
        );
        assert_eq!(
            ProposeFailure::from_transport(false, false, "odd"),
            ProposeFailure::Unknown("odd".into())
        );
    }

    #[test]
    fn every_cause_has_a_plain_sentence_and_a_next_step() {
        let all = [
            ProposeFailure::NoKey,
            ProposeFailure::ModelRefused,
            ProposeFailure::Network,
            ProposeFailure::Timeout,
            ProposeFailure::RepoUnreadable("acme/portal could not be read".into()),
            ProposeFailure::Refused("acme/portal is not a local git clone.".into()),
            ProposeFailure::Unknown("HTTP 500".into()),
        ];
        let mut causes = std::collections::BTreeSet::new();
        for failure in &all {
            let text = failure.message();
            assert!(text.len() > 30, "{failure:?} has a real sentence: {text:?}");
            assert!(
                text.to_lowercase().contains("retry"),
                "{failure:?} says what to do next: {text:?}"
            );
            assert!(
                !text.to_lowercase().contains("scan"),
                "client text says inspection, never scan: {text:?}"
            );
            assert!(!text.contains('\u{2014}'), "no em dash: {text:?}");
            causes.insert(failure.cause());
        }
        assert_eq!(causes.len(), all.len(), "each cause has its own name");
    }

    #[test]
    fn the_refusal_sentence_carries_the_servers_words() {
        let text =
            ProposeFailure::Refused("acme/portal is not a local git clone.".into()).message();
        assert!(
            text.contains("acme/portal is not a local git clone."),
            "{text}"
        );
        assert_eq!(ProposeFailure::Refused(String::new()).cause(), "refused");
    }

    #[test]
    fn the_unreadable_repository_sentence_carries_the_servers_words() {
        let text = ProposeFailure::RepoUnreadable("acme/portal: not a folder".into()).message();
        assert!(text.contains("acme/portal: not a folder"), "{text}");
    }

    fn strings(of: &[&str]) -> Vec<String> {
        of.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_missing_repositories_are_the_asked_ones_the_report_does_not_name() {
        let asked = strings(&["acme/a", "acme/b", "acme/c", "acme/b"]);
        let read = strings(&["acme/a"]);
        assert_eq!(
            missing_repos(&asked, &read),
            strings(&["acme/b", "acme/c"]),
            "in the order asked, each once"
        );
        assert!(missing_repos(&asked, &asked).is_empty());
        assert!(missing_repos(&[], &read).is_empty());
    }

    #[test]
    fn the_partial_notice_names_every_missing_repository_and_the_servers_reason() {
        let said = "acme/b: scan failed (not a folder on this machine)";
        let one = partial_message(&strings(&["acme/b"]), Some(said));
        assert!(one.contains("acme/b"), "{one}");
        assert!(one.contains(said), "the servers words are kept: {one}");
        assert!(one.contains("Propose rules"), "it says what to do: {one}");
        let two = partial_message(&strings(&["acme/b", "acme/c"]), None);
        assert!(two.contains("acme/b and acme/c"), "{two}");
        assert!(!two.contains(", and"), "no serial comma: {two}");
        assert!(!two.to_lowercase().contains("scan"), "{two}");
        assert!(!two.contains('\u{2014}'), "no em dash: {two}");
    }
}
