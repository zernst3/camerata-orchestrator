//! The data folder this window was opened on, as the id its server gives with every answer.
//!
//! Projects are numbered from `proj-1` in every data folder, so a write that names only its project
//! can land in another folder when another server answers on the address. Every draft and decision
//! this window sends names the folder too, and the server refuses it when it is not its own.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use camerata_api_types::DATA_FOLDER_HEADER;

/// One for the whole window. It is learned once and stays, whichever server answers later.
#[derive(Clone, Default)]
pub struct AppFolder(Rc<RefCell<Option<String>>>);

impl AppFolder {
    /// Learn the folder from the server on `base`, unless it is known. `Err` when nothing answers.
    pub async fn learn(&self, base: &str) -> Result<(), reqwest::Error> {
        if self.0.borrow().is_some() {
            return Ok(());
        }
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()?;
        let answer = client.get(format!("{base}/api/health")).send().await?;
        let id = answer.headers().get(DATA_FOLDER_HEADER);
        if let Some(id) = id.and_then(|id| id.to_str().ok()) {
            // Two may have asked at once: the first answer stays.
            self.0.borrow_mut().get_or_insert_with(|| id.to_string());
        }
        Ok(())
    }

    /// `request`, naming the folder. A server whose folder has no id gave none, and none is named.
    pub fn named(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match &*self.0.borrow() {
            Some(id) => request.header(DATA_FOLDER_HEADER, id),
            None => request,
        }
    }
}
