//! The requests about the conversations kept per row. None of them reaches a model.

use camerata_api_types::row_chat::{
    AnswerRowChat, AskRowChat, AskedRowChat, ChatId, OpenedRowChat, RowChatList,
};
use camerata_ui::app_folder::AppFolder;
use serde::de::DeserializeOwned;

/// Why a request was not done.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Refused {
    /// The server's word for it; blank when no server answered.
    pub code: String,
    pub message: String,
}

impl Refused {
    /// The conversation or the question was deleted meanwhile, or the project with all of them.
    pub(crate) fn is_gone(&self) -> bool {
        let gone = ["no_such_chat", "no_such_question", "no_such_project"];
        gone.contains(&self.code.as_str())
    }

    /// The question cannot be kept, which is no reason not to ask it.
    pub(crate) fn is_not_kept(&self) -> bool {
        self.code == "chat_not_saved" || self.code == "chats_not_read"
    }
}

fn no_server(message: String) -> Refused {
    Refused {
        code: String::new(),
        message,
    }
}

fn url(project: &str, rest: &str) -> String {
    format!("{}/api/projects/{project}/chats{rest}", crate::bff_base())
}

async fn read<T: DeserializeOwned>(answer: reqwest::Response) -> Result<T, Refused> {
    let status = answer.status();
    let body = answer.text().await.unwrap_or_default();
    if status.is_success() {
        let unread = |_| no_server("the server's answer could not be read".to_string());
        return serde_json::from_str(&body).map_err(unread);
    }
    let said: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
    Err(Refused {
        code: said["code"].as_str().unwrap_or_default().to_string(),
        message: match said["message"].as_str() {
            Some(message) => message.to_string(),
            None => format!("the server answered {status}"),
        },
    })
}

async fn get<T: DeserializeOwned>(request: reqwest::RequestBuilder) -> Result<T, Refused> {
    let answer = request.send().await;
    let lost = |_| no_server("the server could not be reached".to_string());
    read(answer.map_err(lost)?).await
}

async fn post<T: DeserializeOwned>(
    folder: &AppFolder,
    url: String,
    body: &impl serde::Serialize,
) -> Result<T, Refused> {
    let request = reqwest::Client::new().post(url).json(body);
    read(
        crate::server_line::sent(folder, request)
            .await
            .map_err(no_server)?,
    )
    .await
}

pub(crate) async fn list(project: &str) -> Result<RowChatList, Refused> {
    get(reqwest::Client::new().get(url(project, ""))).await
}

/// Which conversation to open.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Wanted {
    /// The newest one of the row with this key.
    OfRow(String),
    Chat(ChatId),
}

pub(crate) async fn open(project: &str, wanted: &Wanted) -> Result<OpenedRowChat, Refused> {
    let (name, value) = match wanted {
        Wanted::OfRow(key) => ("key", key),
        Wanted::Chat(id) => ("chat", &id.0),
    };
    let request = reqwest::Client::new().get(url(project, "/open"));
    get(request.query(&[(name, value)])).await
}

pub(crate) async fn ask(
    folder: &AppFolder,
    project: &str,
    ask: &AskRowChat,
) -> Result<AskedRowChat, Refused> {
    post(folder, url(project, "/ask"), ask).await
}

pub(crate) async fn answer(
    folder: &AppFolder,
    project: &str,
    chat: &ChatId,
    answer: &AnswerRowChat,
) -> Result<(), Refused> {
    let to = url(project, &format!("/{}/answer", chat.0));
    let _: serde_json::Value = post(folder, to, answer).await?;
    Ok(())
}

pub(crate) async fn delete(
    folder: &AppFolder,
    project: &str,
    chat: &ChatId,
) -> Result<(), Refused> {
    let to = url(project, &format!("/{}/delete", chat.0));
    let _: serde_json::Value = post(folder, to, &serde_json::json!({})).await?;
    Ok(())
}
