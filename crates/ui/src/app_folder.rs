//! The data folder this window was opened on, as the id its server gives with every answer.
//!
//! Projects are numbered from `proj-1` in every data folder, so a write that names only its project
//! can land in another folder when another server answers on the address. Every draft and decision
//! this window sends names the folder too, and the server refuses it when it is not its own.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use camerata_api_types::{DATA_FOLDER_HEADER, NO_DATA_FOLDER};
use dioxus::prelude::*;

/// One for the whole window. It is learned once and stays, whichever server answers later.
#[derive(Clone, Default)]
pub struct AppFolder(Rc<RefCell<Option<String>>>);

/// Two are the same when they are one window's.
impl PartialEq for AppFolder {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl AppFolder {
    /// Learn the folder from the server on `base`, unless it is known. `Err` when nothing answers.
    /// A server that gives no id is remembered as that: the next one may be on another folder, and
    /// its id must not be taken for this window's.
    pub async fn learn(&self, base: &str) -> Result<(), reqwest::Error> {
        if self.0.borrow().is_some() {
            return Ok(());
        }
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()?;
        let answer = client.get(format!("{base}/api/health")).send().await?;
        let id = answer.headers().get(DATA_FOLDER_HEADER);
        let id = id.and_then(|id| id.to_str().ok());
        if id.is_some() || answer.status().is_success() {
            // Two may have asked at once: the first answer stays.
            let id = id.unwrap_or(NO_DATA_FOLDER);
            self.0.borrow_mut().get_or_insert_with(|| id.to_string());
        }
        Ok(())
    }

    /// `request`, naming the folder. One that is not known is named as none, which a server with a
    /// folder refuses: a request that names nothing would be served by any.
    pub fn named(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        let id = self.0.borrow();
        request.header(DATA_FOLDER_HEADER, id.as_deref().unwrap_or(NO_DATA_FOLDER))
    }
}

/// The data folder of the window; a new one for a screen mounted alone.
pub fn use_app_folder() -> AppFolder {
    use_hook(|| try_consume_context().unwrap_or_default())
}

/// [`use_app_folder`] in a form every handler of a screen can copy.
pub fn use_app_folder_copy() -> Signal<AppFolder> {
    let folder = use_app_folder();
    use_signal(|| folder)
}
