//! Look-ups in the inspected code for one question of the chat: the request to the server, the
//! rounds and the list the app writes below the answer. What a marker is and how a place is
//! checked is in `camerata_ui_core::chat_router`.

use super::*;
use camerata_api_types::chat_look_up::{
    LookUp, LookUpReq, LookUpResp, LookedAt, LookedUp, Place, LOOK_UPS_PER_QUESTION, LOOK_UP_ROUNDS,
};
use camerata_ui_core::chat_router::{
    look_up_note, look_up_piece_id, named_places, parse_look_ups, Assembled,
};
use camerata_ui_core::source::short_sha;

/// What one question looked up so far. It rides on the [`ChatContext`], so its results go into
/// the request where every other piece of this question goes: behind the part that the next
/// question sends again.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct LookUps {
    pub done: Vec<LookedUp>,
    /// Asked for over the limit.
    pub not_run: usize,
    /// No further round comes.
    pub last: bool,
}

impl LookUps {
    pub(crate) fn note(&self) -> String {
        look_up_note(self.done.len(), self.not_run, self.last)
    }
}

/// The rounds of one question.
pub(crate) struct Rounds {
    left: usize,
}

impl Rounds {
    /// No round at all when the chat is not about a row whose code can be read.
    pub(crate) fn of(ctx: &ChatContext) -> Self {
        let open = ctx.client_allowed() && ctx.finding.as_ref().is_some_and(|f| f.code.is_open());
        Self {
            left: if open { LOOK_UP_ROUNDS } else { 0 },
        }
    }

    /// Run what `answer` asks for and put the results on `ctx`. `false` when it asks for nothing
    /// or no round is left.
    pub(super) async fn run<C: ChatCaller>(
        &mut self,
        caller: &C,
        ctx: &mut ChatContext,
        model: &str,
        answer: &str,
    ) -> bool {
        if self.left == 0 {
            return false;
        }
        let mut asked = parse_look_ups(answer);
        let (Some(f), false) = (ctx.finding.clone(), asked.is_empty()) else {
            return false;
        };
        self.left -= 1;
        // The same thing again brings nothing new.
        asked.retain(|a| !ctx.look_ups.done.iter().any(|d| d.look_up == *a));
        let room = LOOK_UPS_PER_QUESTION.saturating_sub(ctx.look_ups.done.len());
        ctx.look_ups.not_run += asked.len().saturating_sub(room);
        asked.truncate(room);
        if !asked.is_empty() {
            let req = LookUpReq {
                key: f.site_key.clone(),
                mark: f.code.mark.clone(),
                model: model.to_string(),
                look_ups: asked,
            };
            let done = match caller.look_up(&f, &req).await {
                Ok(done) => done,
                Err(why) => failed(req.look_ups, &why),
            };
            ctx.look_ups.done.extend(done);
        }
        if ctx.look_ups.done.len() >= LOOK_UPS_PER_QUESTION {
            self.left = 0;
        }
        ctx.look_ups.last = self.left == 0;
        true
    }
}

/// The look-ups of a request that got no answer. That is a failure and never "nothing found".
fn failed(asked: Vec<LookUp>, why: &str) -> Vec<LookedUp> {
    asked
        .into_iter()
        .map(|look_up| LookedUp {
            look_up,
            refused: Some(why.to_string()),
            places: Vec::new(),
            more: false,
            text: "It did not run, so nothing was found out.\n".to_string(),
        })
        .collect()
}

/// `POST /api/projects/:id/chat/look-up?inspection=<id>`: in the inspection `about` was read from.
pub(super) async fn send_look_up(
    folder: &camerata_ui::app_folder::AppFolder,
    about: &FindingContext,
    req: &LookUpReq,
) -> Result<Vec<LookedUp>, String> {
    let project_id = &about.project_id;
    let inspection: Vec<(&str, &str)> = match about.inspection.as_str() {
        "" => Vec::new(),
        id => vec![("inspection", id)],
    };
    let resp = crate::server_line::sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{project_id}/chat/look-up",
                crate::bff_base()
            ))
            .query(&inspection)
            .json(req),
    )
    .await
    .map_err(|_| "The app's server could not be reached.".to_string())?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let said = serde_json::from_str::<serde_json::Value>(&body).unwrap_or_default();
        let why = [&said["message"], &said["error"]]
            .into_iter()
            .find_map(|v| v.as_str())
            .filter(|w| !w.trim().is_empty());
        return Err(why.map_or_else(|| format!("The server answered {status}."), str::to_string));
    }
    serde_json::from_str::<LookUpResp>(&body)
        .map(|r| r.looked_up)
        .map_err(|_| "The server's answer could not be read.".to_string())
}

// ── Below the answer ──────────────────────────────────────────────────────────────────────

/// What the app says below the answer `text`, given with `sent`. `None` when there is nothing to say.
pub(super) fn looked_at_for(
    ctx: &ChatContext,
    text: &str,
    sent: &Assembled,
    cost_usd: Option<f64>,
) -> Option<LookedAt> {
    let f = ctx.finding.as_ref().filter(|f| f.code.is_open())?;
    let whole =
        |id: &str| sent.included.iter().any(|i| i == id) && !sent.cut.iter().any(|i| i == id);
    let mut code = f.code.clone();
    if !whole(FOCUSED_FINDING_PIECE) {
        code.shown = None;
    }
    let look_ups: Vec<(LookedUp, bool)> = ctx
        .look_ups
        .done
        .iter()
        .enumerate()
        .map(|(at, l)| {
            let kept = LookedUp {
                text: String::new(),
                ..l.clone()
            };
            (kept, whole(&look_up_piece_id(at)))
        })
        .collect();
    let read: Vec<LookedUp> = look_ups
        .iter()
        .filter(|(_, whole)| *whole)
        .map(|(l, _)| l.clone())
        .collect();
    let named = named_places(text, &code, &read);
    (!look_ups.is_empty() || !named.is_empty()).then(|| LookedAt {
        project_id: f.project_id.clone(),
        repo: f.repo.clone(),
        commit: f.code.commit.clone(),
        look_ups,
        named,
        cost_micros: cost_usd.map(|usd| (usd * 1e6).round() as u64),
    })
}

/// One look-up in a line: what was asked and what came of it.
pub(crate) fn looked_up_line(l: &LookedUp, whole: bool) -> String {
    let asked = match &l.look_up {
        LookUp::Find { name } => format!("Find {name}"),
        LookUp::Open { path, from, to } => match l.places.first() {
            Some(p) => format!("Open {}, lines {} to {}", p.path, p.from, p.to),
            None => format!("Open {path}, lines {from} to {to}"),
        },
    };
    let came = match (&l.refused, &l.look_up) {
        (Some(why), _) => format!(": did not run. {why}"),
        (None, LookUp::Open { .. }) => String::new(),
        (None, LookUp::Find { .. }) => match (l.places.len(), l.more) {
            (0, true) => ": did not run to its end, so nothing was found out".to_string(),
            (0, false) => ": no line in the files the inspection covers".to_string(),
            (1, false) => ": 1 line".to_string(),
            (n, false) => format!(": {n} lines"),
            (1, true) => ": the first line, there are more".to_string(),
            (n, true) => format!(": the first {n} lines, there are more"),
        },
    };
    let cut = if whole || l.refused.is_some() {
        ""
    } else {
        " (too long for this question, so the assistant did not get all of it)"
    };
    format!("{asked}{came}{cut}")
}

/// `path:12` or `path:12-20`.
pub(crate) fn place_words(p: &Place) -> String {
    if p.from == p.to {
        format!("{}:{}", p.path, p.from)
    } else {
        format!("{}:{}-{}", p.path, p.from, p.to)
    }
}

pub(crate) const LOOKED_AT_MARK: &str = "chat-looked-at";
pub(crate) const LOOKED_AT_PLACE_MARK: &str = "chat-looked-at-place";
/// Said of a place the answer names that no code sent with the question covers.
pub(crate) const NOT_SHOWN: &str = "not among the places it was shown";

/// A place the reviewer pressed, with what the code viewer needs to open it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PressedPlace {
    pub project_id: String,
    pub repo: String,
    pub commit: String,
    pub place: Place,
}

/// The list below an answer. A press on a place hands it to `on_open`.
#[component]
pub(super) fn LookedAtList(at: LookedAt, on_open: Callback<PressedPlace>) -> Element {
    let at_open = at.clone();
    let commit = short_sha(&at.commit).to_string();
    let place = |p: Place| {
        let words = place_words(&p);
        let pressed = PressedPlace {
            project_id: at_open.project_id.clone(),
            repo: at_open.repo.clone(),
            commit: at_open.commit.clone(),
            place: p,
        };
        rsx! {
            button {
                class: "chat-looked-at-place",
                "data-test": LOOKED_AT_PLACE_MARK,
                title: "Open this place in the code viewer",
                onclick: move |_| on_open.call(pressed.clone()),
                "{words}"
            }
        }
    };
    rsx! {
        div { class: "chat-looked-at", "data-test": LOOKED_AT_MARK,
            if !at.look_ups.is_empty() {
                div { class: "chat-looked-at-head", "Looked at, in commit {commit}" }
                ul {
                    for (n, (l, whole)) in at.look_ups.iter().enumerate() {
                        li { key: "{n}",
                            if l.places.len() > 1 {
                                details {
                                    summary { "{looked_up_line(l, *whole)}" }
                                    for p in l.places.iter().cloned() {
                                        {place(p)}
                                    }
                                }
                            } else {
                                span { "{looked_up_line(l, *whole)}" }
                                if let Some(p) = l.places.first().cloned() {
                                    {place(p)}
                                }
                            }
                        }
                    }
                }
            }
            if !at.named.is_empty() {
                div { class: "chat-looked-at-head", "Places the answer names" }
                ul {
                    for (n, named) in at.named.iter().enumerate() {
                        li { key: "{n}",
                            if named.shown {
                                {place(named.place.clone())}
                            } else {
                                span { "{place_words(&named.place)}: {NOT_SHOWN}" }
                            }
                        }
                    }
                }
            }
            if let Some(micros) = at.cost_micros.filter(|_| !at.look_ups.is_empty()) {
                div { class: "dim", "This question cost ${micros as f64 / 1e6:.2}." }
            }
        }
    }
}
