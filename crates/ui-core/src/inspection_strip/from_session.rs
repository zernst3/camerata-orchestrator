//! From what the window knows of a project's inspection, while it runs and after it ended, to the
//! [`Run`] the run chip speaks of (#1514).

use camerata_api_types::cost_checkpoint::CostCheckpoint;

use super::{run_chip, Parts, Run};

/// What the window knows of one project's inspection. The default is a project without a run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    /// It was asked for and the server has not answered yet.
    pub starting: bool,
    pub running: bool,
    /// The parts done and planned; `None` until the run has said them.
    pub parts: Option<(usize, usize)>,
    /// It runs, as far as anyone knows, and the server does not answer.
    pub out_of_reach: bool,
    /// Where it stands against its spend limit. A stop there stays after the run ended.
    pub checkpoint: Option<CostCheckpoint>,
    /// The person saw the stop at the limit and chose **Stop here**.
    pub left_at_limit: bool,
    /// Why it failed or did not start.
    pub failed: Option<String>,
}

impl Run {
    /// The run of `session`. A stop at the spend limit is told before anything else: it waits for a
    /// person.
    pub fn from_session(session: &Session) -> Self {
        let (done, total) = session.parts.unwrap_or_default();
        let parts = Parts { done, total };
        let spent_usd = session.checkpoint.as_ref().map_or(0.0, |c| c.spent_usd);
        let limit_usd = session.checkpoint.as_ref().map(|c| c.approved_usd);
        let stopped_at = session.checkpoint.as_ref().filter(|c| c.stopped);
        if let Some(limit) = stopped_at.filter(|_| !session.starting) {
            let parts = Parts {
                done: limit.pieces_done,
                total: limit.pieces_done + limit.pieces_left,
            };
            return if session.left_at_limit {
                Self::Stopped {
                    parts,
                    cost_usd: Some(limit.spent_usd),
                    can_resume: true,
                }
            } else {
                Self::Paused {
                    parts,
                    spent_usd,
                    limit_usd,
                }
            };
        }
        if session.starting || session.running {
            return Self::Running {
                parts,
                spent_usd,
                limit_usd,
            };
        }
        match &session.failed {
            Some(reason) => Self::Failed {
                reason: reason.clone(),
                cost_usd: None,
            },
            None => Self::NotRun,
        }
    }
}

/// The chip of `session` ([`run_chip`]). A run the server says nothing about is neither starting
/// nor failed.
pub fn session_chip(session: &Session) -> Option<String> {
    if session.running && session.out_of_reach {
        return Some("Inspection running: no answer from the server".to_string());
    }
    run_chip(&Run::from_session(session))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_limit() -> Option<CostCheckpoint> {
        Some(CostCheckpoint {
            approved_usd: 5.0,
            spent_usd: 4.8,
            pieces_done: 14,
            pieces_left: 26,
            stopped: true,
            ..CostCheckpoint::default()
        })
    }

    fn chip(session: Session) -> Option<String> {
        session_chip(&session)
    }

    #[test]
    fn a_running_inspection_says_its_parts() {
        let running = Session {
            running: true,
            ..Session::default()
        };
        assert_eq!(chip(running.clone()).unwrap(), "Inspection starting");
        let with = |parts| Session {
            parts: Some(parts),
            ..running.clone()
        };
        assert_eq!(chip(with((0, 0))).unwrap(), "Inspection starting");
        let text = "Inspection running: 14 of 40 parts";
        assert_eq!(chip(with((14, 40))).unwrap(), text);
    }

    #[test]
    fn a_start_without_an_answer_is_starting_whatever_was_before() {
        for before in [at_limit(), None] {
            let session = Session {
                starting: true,
                checkpoint: before,
                failed: Some("The run before failed.".into()),
                ..Session::default()
            };
            assert_eq!(chip(session).unwrap(), "Inspection starting");
        }
    }

    /// The run that stopped at its limit has ended for the server. It waits for a person all the
    /// same, until that person has answered.
    #[test]
    fn a_stop_at_the_limit_stays_until_it_is_answered() {
        for running in [true, false] {
            let session = Session {
                running,
                parts: Some((14, 40)),
                checkpoint: at_limit(),
                ..Session::default()
            };
            assert_eq!(chip(session.clone()).unwrap(), "Paused at the spend limit");
            let left = Session {
                left_at_limit: true,
                ..session
            };
            assert_eq!(chip(left), None);
        }
    }

    #[test]
    fn a_checkpoint_on_the_way_is_no_pause() {
        let session = Session {
            running: true,
            parts: Some((3, 40)),
            checkpoint: at_limit().map(|c| CostCheckpoint {
                stopped: false,
                ..c
            }),
            ..Session::default()
        };
        assert!(chip(session).unwrap().contains("3 of 40"));
    }

    #[test]
    fn no_answer_is_no_failure() {
        let session = Session {
            running: true,
            out_of_reach: true,
            failed: Some("Lost contact.".into()),
            ..Session::default()
        };
        let text = chip(session).unwrap();
        assert!(
            text.contains("running") && text.contains("no answer"),
            "{text}"
        );
    }

    #[test]
    fn a_failed_run_says_so_and_a_finished_one_nothing() {
        let failed = Session {
            failed: Some("No credit.".into()),
            ..Session::default()
        };
        assert_eq!(chip(failed).unwrap(), "Inspection failed");
        assert_eq!(chip(Session::default()), None);
    }
}
