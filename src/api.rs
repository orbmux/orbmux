use crate::{config::Config, model::Control, provider::RequestReply, server, sessions::archive};
use anyhow::Result;
use reqwest::{Client, RequestBuilder};
use serde::de::DeserializeOwned;
use std::borrow::Cow;

pub struct Api<'a> {
    http: Client,
    url: String,
    token: Cow<'a, str>,
}

impl<'a> Api<'a> {
    pub fn new(config: &'a Config) -> Result<Self> {
        Ok(Self {
            http: server::http_client()?,
            url: format!("http://{}", config.listen),
            token: Cow::Borrowed(&config.control_token),
        })
    }

    pub fn background(&self) -> Api<'static> {
        Api {
            http: self.http.clone(),
            url: self.url.clone(),
            token: Cow::Owned(self.token.to_string()),
        }
    }

    pub fn get(&self, path: &str) -> RequestBuilder {
        self.http
            .get(format!("{}{path}", self.url))
            .bearer_auth(&self.token)
    }

    pub fn post(&self, path: &str) -> RequestBuilder {
        self.http
            .post(format!("{}{path}", self.url))
            .bearer_auth(&self.token)
    }

    pub fn control(&self, action: Control) -> RequestBuilder {
        self.post("/control").json(&action)
    }

    pub fn respond(&self, reply: RequestReply) -> RequestBuilder {
        self.post("/control/respond").json(&reply)
    }

    pub fn set_archived(&self, session: String, archived: bool) -> RequestBuilder {
        self.post(archive::PATH)
            .json(&archive::Change { session, archived })
    }

    pub fn delete_session(
        &self,
        session: String,
        decision: crate::sessions::delete::Decision,
    ) -> RequestBuilder {
        use crate::sessions::delete::{PATH, Request};
        self.post(PATH)
            .json(&Request { session, decision })
            .timeout(std::time::Duration::from_secs(60))
    }
}

/// An explicit rejection can be corrected. A gateway or transport failure
/// can also mean the operation succeeded and only its response was lost.
#[derive(Debug)]
pub struct Rejected(String);

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Rejected {}

pub async fn body(request: RequestBuilder) -> Result<String> {
    let response = request.send().await?;
    let status = response.status();
    let body = response.text().await?;
    if !status.is_success() {
        let message = format!("orb returned {status}: {body}");
        if status.is_client_error() && status != reqwest::StatusCode::REQUEST_TIMEOUT {
            return Err(Rejected(message).into());
        }
        anyhow::bail!(message);
    }
    Ok(body)
}

pub async fn json<T: DeserializeOwned>(request: RequestBuilder) -> Result<T> {
    Ok(serde_json::from_str(&body(request).await?)?)
}
